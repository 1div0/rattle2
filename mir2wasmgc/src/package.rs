//! Write a web package. Only the MIR is proven.
use crate::Source;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const ABI_SCHEMA: u32 = 1;

fn wasm_opt_version_is_supported(stdout: &[u8]) -> bool {
    std::str::from_utf8(stdout).is_ok_and(|it| it.trim() == "wasm-opt version 133")
}

fn encode_u32(mut value: u32, bytes: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        bytes.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn encode_i64(mut value: i64, bytes: &mut Vec<u8>) {
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        let done = (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0);
        bytes.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

fn decode_u32(bytes: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*at).ok_or("truncated WebAssembly section")?;
        *at += 1;
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("invalid WebAssembly unsigned LEB128".into())
}

fn append_global(payload: &[u8], contract: u64) -> Result<(Vec<u8>, u32), String> {
    let mut at = 0;
    let count = decode_u32(payload, &mut at)?;
    let mut result = Vec::with_capacity(payload.len() + 12);
    encode_u32(count.checked_add(1).ok_or("too many globals")?, &mut result);
    result.extend_from_slice(&payload[at..]);
    // i64, immutable, i64.const, and the end of its initializer expression.
    result.extend_from_slice(&[0x7e, 0x00, 0x42]);
    encode_i64(contract as i64, &mut result);
    result.push(0x0b);
    Ok((result, count))
}

fn append_export(payload: &[u8], global: u32) -> Result<Vec<u8>, String> {
    let mut at = 0;
    let count = decode_u32(payload, &mut at)?;
    let mut result = Vec::with_capacity(payload.len() + 12);
    encode_u32(count.checked_add(1).ok_or("too many exports")?, &mut result);
    result.extend_from_slice(&payload[at..]);
    encode_u32(8, &mut result);
    result.extend_from_slice(b"contract");
    result.push(0x03); // ExportKind::Global
    encode_u32(global, &mut result);
    Ok(result)
}

/// Add the package ABI global after wasm-opt has finished rewriting the module.
/// Keeping this small post-pass avoids exposing a package-only contract through
/// the general MIR module writer and leaves all ordinary Wasm modules unchanged.
fn add_contract_global(wasm: &[u8], contract: u64) -> Result<Vec<u8>, String> {
    if wasm.len() < 8 || &wasm[..8] != b"\0asm\x01\0\0\0" {
        return Err("wasm-opt produced an invalid WebAssembly module".into());
    }
    let mut input = 8;
    let mut output = wasm[..8].to_vec();
    let mut global = None;
    let mut exported = false;
    while input < wasm.len() {
        let id = wasm[input];
        input += 1;
        let size = decode_u32(wasm, &mut input)? as usize;
        let end = input
            .checked_add(size)
            .ok_or("WebAssembly section is too large")?;
        let payload = wasm
            .get(input..end)
            .ok_or("truncated WebAssembly section")?;
        input = end;
        let payload = match id {
            6 => {
                if global.is_some() {
                    return Err("duplicate WebAssembly global section".into());
                }
                let (payload, index) = append_global(payload, contract)?;
                global = Some(index);
                payload
            }
            7 => {
                if exported {
                    return Err("duplicate WebAssembly export section".into());
                }
                let index = global.ok_or("WebAssembly export section precedes globals")?;
                exported = true;
                append_export(payload, index)?
            }
            _ => payload.to_vec(),
        };
        output.push(id);
        encode_u32(payload.len() as u32, &mut output);
        output.extend_from_slice(&payload);
    }
    if global.is_none() || !exported {
        return Err("WebAssembly module has no global or export section".into());
    }
    Ok(output)
}

fn abi_contract(description: &crate::describe::Description) -> Result<(String, u64), String> {
    let json = serde_json::to_vec(description).map_err(|error| error.to_string())?;
    let digest = Sha256::digest(json);
    let mut value = 0u64;
    for &byte in &digest[..8] {
        value = (value << 8) | u64::from(byte);
    }
    Ok((format!("{value:016x}"), value))
}

/// Build one module and optimize it with the Binaryen pinned by flake.lock.
pub fn package(sources: Vec<Source>, out: &Path) -> Result<(), String> {
    let (module, description) = crate::config::web(sources)?;
    let (declarations, bindings) = crate::typescript::generate(&description)?;
    let (contract, contract_value) = abi_contract(&description)?;
    #[derive(serde::Serialize)]
    struct Index {
        #[serde(flatten)]
        description: crate::describe::Description,
        schema: u32,
        contract: String,
        bindings: snek_ffi::typescript::Bindings,
    }
    let index = serde_json::to_string(&Index {
        description,
        schema: ABI_SCHEMA,
        contract,
        bindings,
    })
    .map_err(|e| e.to_string())?;
    let version = Command::new("wasm-opt")
        .arg("--version")
        .output()
        .map_err(|e| format!("snek js needs wasm-opt from the dev shell: {e}"))?;
    if !version.status.success() || !wasm_opt_version_is_supported(&version.stdout) {
        return Err("snek js needs wasm-opt version 133 from the dev shell".into());
    }
    let io = |error: std::io::Error| error.to_string();
    let dir = tempfile::tempdir().map_err(io)?;
    let raw = dir.path().join("raw.wasm");
    let wasm = dir.path().join("index.wasm");
    fs::write(&raw, module).map_err(io)?;
    let status = Command::new("wasm-opt")
        .args([
            "--enable-gc",
            "--enable-reference-types",
            "--enable-simd",
            "--enable-bulk-memory",
            "--enable-multivalue",
            "--enable-nontrapping-float-to-int",
            "--enable-sign-ext",
            "--enable-mutable-globals",
            "-O3",
        ])
        .arg(raw)
        .arg("-o")
        .arg(&wasm)
        .status()
        .map_err(io)?;
    if !status.success() {
        return Err(format!("wasm-opt failed with {status}"));
    }
    fs::create_dir_all(out).map_err(io)?;
    let wasm = fs::read(wasm).map_err(io)?;
    fs::write(
        out.join("index.wasm"),
        add_contract_global(&wasm, contract_value)?,
    )
    .map_err(io)?;
    fs::write(out.join("index.json"), index).map_err(io)?;
    for file in ["index.d.ts", "index.d.mts"] {
        fs::write(out.join(file), &declarations).map_err(io)?;
    }
    fs::write(out.join("index.mjs"), include_str!("../web.mjs")).map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod test {
    use super::wasm_opt_version_is_supported;

    #[test]
    fn accepts_wasm_opt_lf_and_crlf() {
        assert!(wasm_opt_version_is_supported(b"wasm-opt version 133\n"));
        assert!(wasm_opt_version_is_supported(b"wasm-opt version 133\r\n"));
        assert!(!wasm_opt_version_is_supported(b"wasm-opt version 132\n"));
    }
}
