//! A deterministic differential fuzzer for the MIR backends.
//!
//! The generator deliberately emits only defined, initialized values.  This is important for a useful
//! byte comparison because MIR leaves padding and NaN payloads unspecified.  The fuzzer is a test of
//! `mirtext`, the translators, LLVM and the generated Rust.  Rattle's proof still ends at MIR.

use mir2llvm::{Facts, Options, Request, Target};
use mir2llvm_tv::subject;
use mir2llvm_tv::verdict::{self, Kind};
use rattle_ir::{parse, syntax::Program};
use std::fmt::Write as _;
use std::fs;
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Stdio;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

// Keep one combined module per seed batch. The individual functions stay small so the CI gate
// remains cheap while covering the high-risk MIR families.
const FUNCTIONS_PER_SEED: usize = 16;
const DEFAULT_SEEDS: u64 = 2;
const DEFAULT_MINUTES: f64 = 0.25;

fn main() -> std::process::ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mir2llvm-fuzz: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tier {
    Mir,
    Rt,
}

#[derive(Clone, Copy, Debug)]
struct Config {
    seeds: u64,
    minutes: f64,
    tier: Tier,
    native: bool,
}

fn run(words: Vec<String>) -> Result<()> {
    let mut config = Config {
        seeds: DEFAULT_SEEDS,
        minutes: DEFAULT_MINUTES,
        tier: Tier::Mir,
        native: true,
    };
    let mut it = words.iter();
    while let Some(word) = it.next() {
        match word.as_str() {
            "--seeds" => config.seeds = parse_u64(it.next(), word)?,
            "--minutes" => config.minutes = parse_f64(it.next(), word)?,
            "--tier1" | "mir" => config.tier = Tier::Mir,
            "--tier2" | "rt" => config.tier = Tier::Rt,
            "--no-native" => config.native = false,
            "--help" | "-h" => {
                println!(
                    "usage: mir2llvm-fuzz [--tier1|--tier2] [--seeds N] [--minutes M] [--no-native]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument `{word}`")),
        }
    }
    if config.seeds == 0 {
        return Err("--seeds must be greater than zero".into());
    }
    if !config.minutes.is_finite() || config.minutes < 0.0 {
        return Err("--minutes must be a finite non-negative number".into());
    }
    match config.tier {
        Tier::Mir => run_mir(config),
        Tier::Rt => run_rt(config),
    }
}

fn parse_u64(value: Option<&String>, option: &str) -> Result<u64> {
    value
        .ok_or_else(|| format!("{option} needs a value"))?
        .parse()
        .map_err(|_| format!("{option} needs an unsigned integer"))
}

fn parse_f64(value: Option<&String>, option: &str) -> Result<f64> {
    value
        .ok_or_else(|| format!("{option} needs a value"))?
        .parse()
        .map_err(|_| format!("{option} needs a number"))
}

fn run_mir(config: Config) -> Result<()> {
    let started = Instant::now();
    let budget = Duration::from_secs_f64(config.minutes * 60.0);
    let mut mir = String::new();
    let mut exports = Vec::new();
    let mut inputs = Vec::new();
    let mut generated = 0;
    for seed in 0..config.seeds {
        let batch = MirBatch::new(seed);
        mir.push_str(&batch.text);
        exports.extend(batch.exports);
        inputs.extend(batch.inputs);
        generated += FUNCTIONS_PER_SEED;
        if !budget.is_zero() && started.elapsed() >= budget {
            break;
        }
    }
    if exports.is_empty() {
        return Err("the time budget ended before a seed was generated".into());
    }
    let program =
        parse::parse(&mir).map_err(|error| format!("generated MIR is invalid: {error}"))?;
    validate_tv(&program, &mir, &exports)?;
    validate_wasm(&program, &mir, &exports)?;
    // `mir2rs` has an independent emitter and is part of the differential check even when a host has
    // no C compiler.  Native execution is an explicit second stage so the CI gate can report the
    // parser/TV check separately on hosts without LLVM.
    let rust = mir2rs::translate(&program, &exports)
        .map_err(|error| format!("mir2rs refused generated MIR: {error}"))?;
    if config.native {
        run_native(&program, &mir, &rust, &exports, &inputs)?;
    }
    eprintln!(
        "tier1: checked {generated} functions from {} deterministic seeds",
        inputs.len() / FUNCTIONS_PER_SEED
    );
    Ok(())
}

fn validate_tv(program: &Program, mir: &str, exports: &[String]) -> Result<()> {
    validate_tv_program(program, exports, mir)
}

fn validate_tv_program(program: &Program, exports: &[String], context: &str) -> Result<()> {
    let options = Options {
        target: Target::host().ok_or("tier1 needs a supported host target")?,
        facts: Facts::ALL,
        ..Options::default()
    };
    let request = Request {
        exports,
        ..Request::default()
    };
    let module = mir2llvm::translate(program, &request, &options)
        .map_err(|error| format!("mir2llvm refused generated MIR: {error}"))?;
    let reports = subject::walk(program, &module.text, exports)
        .map_err(|error| format!("mir2llvm-tv refused generated MIR: {error}\n{context}"))?;
    let (all, work) = verdict::settle(&[reports], 10)
        .map_err(|error| format!("mir2llvm-tv could not settle generated MIR: {error}"))?;
    let verdicts = all.first().ok_or("mir2llvm-tv returned no verdicts")?;
    for verdict in verdicts {
        if verdict.kind != Kind::Validated {
            return Err(format!(
                "mir2llvm-tv found {:?} in {} after {} goals\n{context}",
                verdict.kind, verdict.path, work.goals
            ));
        }
    }
    Ok(())
}

fn validate_wasm(program: &Program, mir: &str, exports: &[String]) -> Result<()> {
    let options = Options {
        target: Target::Wasm32,
        ..Options::default()
    };
    let request = Request {
        exports,
        ..Request::default()
    };
    let module = mir2llvm::translate(program, &request, &options)
        .map_err(|error| format!("wasm32 translation refused generated MIR: {error}\n{mir}"))?;
    if !module.text.contains("mir2llvm_abort") {
        return Err("wasm32 strict-operation batch has no overflow trap path".into());
    }
    let reports = subject::walk(program, &module.text, exports)
        .map_err(|error| format!("mir2llvm-tv refused generated wasm32 MIR: {error}\n{mir}"))?;
    let (all, _) = verdict::settle(&[reports], 10)
        .map_err(|error| format!("mir2llvm-tv could not settle generated wasm32 MIR: {error}"))?;
    for verdict in all.first().into_iter().flatten() {
        if verdict.kind != Kind::Validated {
            return Err(format!(
                "mir2llvm-tv found {:?} in generated wasm32 {}",
                verdict.kind, verdict.path
            ));
        }
    }
    Ok(())
}

/// Compile one combined module at both optimization levels and compare the output of every export.
fn run_native(
    program: &Program,
    mir: &str,
    rust: &str,
    exports: &[String],
    inputs: &[u64],
) -> Result<()> {
    let target = Target::host().ok_or("native tier1 execution needs a supported host target")?;
    let folder = temp_folder("mir2llvm-fuzz");
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let request = Request {
        exports,
        ..Request::default()
    };
    let checked = Options {
        target,
        is_checked: true,
        is_sanitized: true,
        ..Options::default()
    };
    let optimized = Options {
        target,
        facts: Facts::ALL,
        ..Options::default()
    };
    let o0 = mir2llvm::translate(program, &request, &checked)
        .map_err(|error| format!("checked -O0 translation failed: {error}"))?;
    let o3 = mir2llvm::translate(program, &request, &optimized)
        .map_err(|error| format!("-O3 translation failed: {error}"))?;
    let o0_ll = write(&folder.join("o0.ll"), &o0.text)?;
    let o3_ll = write(&folder.join("o3.ll"), &o3.text)?;
    let o0_obj = object(&o0_ll, 0, &checked)?;
    let o3_obj = object(&o3_ll, 3, &optimized)?;
    let harness = write(&folder.join("main.c"), &c_harness(exports, inputs))?;
    let checked_out = compile_c(&folder, &harness, &o0_obj, "checked")?;
    let optimized_out = compile_c(&folder, &harness, &o3_obj, "optimized")?;
    let checked_answers = execute(&checked_out)?;
    let optimized_answers = execute(&optimized_out)?;
    if checked_answers != optimized_answers {
        let shrunk = shrink_mir(mir, |candidate| native_mismatch(candidate, exports, inputs));
        let path = folder.join("failure.mir");
        let _ = fs::write(&path, shrunk);
        let inputs_path = folder.join("failure.inputs");
        let _ = fs::write(
            &inputs_path,
            inputs
                .iter()
                .map(|input| format!("{input}\n"))
                .collect::<String>(),
        );
        return Err(format!(
            "checked -O0 and -O3 differ, minimized case is {} with inputs {}",
            path.display(),
            inputs_path.display()
        ));
    }
    let rust_answers = run_mir2rs(&folder, rust, exports, inputs)?;
    if checked_answers != rust_answers {
        return Err("mir2rs differs from checked -O0 output".into());
    }
    Ok(())
}

/// Re-run the complete native comparison for a shrink candidate. Keeping this predicate exact is
/// important. A parser-only shrink can silently turn a backend mismatch into an unrelated smaller
/// program and produce a misleading regression fixture.
fn native_mismatch(mir: &str, exports: &[String], inputs: &[u64]) -> bool {
    let Ok(program) = parse::parse(mir) else {
        return false;
    };
    let target = match Target::host() {
        Some(target) => target,
        None => return false,
    };
    let request = Request {
        exports,
        ..Request::default()
    };
    let checked = Options {
        target,
        is_checked: true,
        is_sanitized: true,
        ..Options::default()
    };
    let optimized = Options {
        target,
        facts: Facts::ALL,
        ..Options::default()
    };
    let Ok(o0) = mir2llvm::translate(&program, &request, &checked) else {
        return false;
    };
    let Ok(o3) = mir2llvm::translate(&program, &request, &optimized) else {
        return false;
    };
    let folder = temp_folder(&format!("mir2llvm-fuzz-shrink-{}", std::process::id()));
    if fs::create_dir_all(&folder).is_err() {
        return false;
    }
    let Ok(o0_ll) = write(&folder.join("o0.ll"), &o0.text) else {
        return false;
    };
    let Ok(o3_ll) = write(&folder.join("o3.ll"), &o3.text) else {
        return false;
    };
    let Ok(o0_obj) = object(&o0_ll, 0, &checked) else {
        return false;
    };
    let Ok(o3_obj) = object(&o3_ll, 3, &optimized) else {
        return false;
    };
    let Ok(harness) = write(&folder.join("main.c"), &c_harness(exports, inputs)) else {
        return false;
    };
    let Ok(checked_path) = compile_c(&folder, &harness, &o0_obj, "shrink-checked") else {
        return false;
    };
    let Ok(optimized_path) = compile_c(&folder, &harness, &o3_obj, "shrink-optimized") else {
        return false;
    };
    let (Ok(left), Ok(right)) = (execute(&checked_path), execute(&optimized_path)) else {
        return false;
    };
    if left != right {
        return true;
    }
    let Ok(rust) = mir2rs::translate(&program, exports) else {
        return false;
    };
    run_mir2rs(&folder, &rust, exports, inputs)
        .map(|answers| answers != left)
        .unwrap_or(false)
}

fn object(module: &Path, level: u32, options: &Options) -> Result<PathBuf> {
    let input = if level == 0 && !options.is_sanitized {
        module.to_path_buf()
    } else {
        let output = module.with_extension("bc");
        let passes = mir2llvm::tools::pipeline(level, options);
        mir2llvm::tools::run_within(
            &mut mir2llvm::tools::passes(&passes, module, &output),
            Duration::from_secs(60),
        )?;
        output
    };
    let output = module.with_extension(if level == 0 { "o0.o" } else { "o3.o" });
    mir2llvm::tools::run_within(
        &mut mir2llvm::tools::llc(&input, level, &output),
        Duration::from_secs(60),
    )?;
    Ok(output)
}

fn c_harness(exports: &[String], inputs: &[u64]) -> String {
    let mut text = String::from("#include <stdint.h>\n#include <stdio.h>\n\n");
    for path in exports {
        let _ = writeln!(
            text,
            "extern uint64_t {}(uint64_t);",
            mir2llvm::symbol(path)
        );
    }
    text.push_str("int main(void) {\n");
    for (path, input) in exports.iter().zip(inputs) {
        let _ = writeln!(
            text,
            "  printf(\"%llu\\n\", (unsigned long long){}({}ULL));",
            mir2llvm::symbol(path),
            input
        );
    }
    text.push_str("  return 0;\n}\n");
    text
}

fn compile_c(folder: &Path, source: &Path, object: &Path, name: &str) -> Result<PathBuf> {
    let output = folder.join(name);
    let runtime = folder.join("runtime.c");
    fs::write(&runtime, mir2llvm::RUNTIME)
        .map_err(|error| format!("{}: {error}", runtime.display()))?;
    let status = Command::new("clang")
        .args(["-std=c11", "-O2", "-fsanitize=address"])
        .arg(source)
        .arg(object)
        .arg(&runtime)
        .args(["-o", output.to_str().ok_or("non-UTF8 output path")?])
        .status()
        .map_err(|error| format!("can't run clang: {error}"))?;
    if !status.success() {
        return Err(format!("clang failed while linking {name}"));
    }
    Ok(output)
}

fn execute(path: &Path) -> Result<Vec<String>> {
    let output = Command::new(path)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .output()
        .map_err(|error| format!("can't run {}: {error}", path.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{} failed: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8(output.stdout)
        .map_err(|error| format!("{} printed non-UTF8 output: {error}", path.display()))?
        .lines()
        .map(String::from)
        .collect())
}

fn run_mir2rs(
    folder: &Path,
    generated: &str,
    exports: &[String],
    inputs: &[u64],
) -> Result<Vec<String>> {
    let [(_, rt), (_, simd)] = mir2rs::runtime();
    let source = format!(
        "#![allow(unsafe_op_in_unsafe_fn)]\nmod rt {{\n{rt}\n}}\nmod simd {{\n{simd}\n}}\nmod mir {{\n{generated}\n}}\nfn main() {{\n{}\n}}\n",
        exports
            .iter()
            .zip(inputs)
            .map(|(path, input)| format!(
                "    println!(\"{{}}\", unsafe {{ mir::{}({input}) }});",
                path.rsplit("::").next().unwrap_or(path)
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let source = write(&folder.join("mir2rs.rs"), &source)?;
    let mut answers = None;
    for (name, flags) in [
        ("mir2rs-debug", ["-Cdebug-assertions=yes", "-Copt-level=0"]),
        ("mir2rs-release", ["-Cdebug-assertions=no", "-Copt-level=3"]),
    ] {
        let output = folder.join(name);
        let status = Command::new("rustc")
            .args(["--edition=2024", "-Awarnings"])
            .args(flags)
            .arg(source.to_str().ok_or("non-UTF8 source path")?)
            .args(["-o", output.to_str().ok_or("non-UTF8 output path")?])
            .status()
            .map_err(|error| format!("can't run rustc: {error}"))?;
        if !status.success() {
            return Err(format!("rustc failed for {name} output"));
        }
        let current = execute(&output)?;
        if let Some(previous) = &answers {
            if previous != &current {
                return Err("mir2rs debug and release outputs differ".into());
            }
        } else {
            answers = Some(current);
        }
    }
    answers.ok_or_else(|| "mir2rs produced no output".into())
}

fn write(path: &Path, text: &str) -> Result<PathBuf> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(path.to_path_buf())
}

fn temp_folder(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()))
}

/// Remove whole functions and statements while preserving a predicate. This is intentionally textual
/// because the input is the small, stable MIR dialect and the resulting file is a useful bug report.
fn shrink_mir(mir: &str, keeps_failure: impl Fn(&str) -> bool) -> String {
    let mut lines: Vec<String> = mir.lines().map(String::from).collect();
    let mut index = 0;
    while index < lines.len() {
        let mut candidate = lines.clone();
        candidate.remove(index);
        let text = candidate.join("\n");
        if !text.trim().is_empty() && keeps_failure(&text) {
            lines = candidate;
        } else {
            index += 1;
        }
    }
    lines.join("\n")
}

fn run_rt(config: Config) -> Result<()> {
    let started = Instant::now();
    let budget = Duration::from_secs_f64(config.minutes * 60.0);
    let mut batch = RtBatch::new();
    batch.source.push_str(
        "#![targets(\"x86_64-linux\")]\n\
         #[derive(Drop)]\nstruct FuzzPair { first: u8, second: u32, third: u64 }\n\
         enum FuzzChoice { Left(u64), Right(u64) }\n\n",
    );
    for seed in 0..config.seeds {
        let (module, input) = rt_module(seed);
        batch.source.push_str(&module);
        batch.exports.push(format!("fuzz_rt::f{seed}"));
        batch.inputs.push(input);
        if !budget.is_zero() && started.elapsed() >= budget {
            break;
        }
    }
    if batch.exports.is_empty() {
        return Err("the time budget ended before a seed was generated".into());
    }
    batch.source.push_str("fn main() {\n");
    for (path, input) in batch.exports.iter().zip(&batch.inputs) {
        let function = path
            .rsplit("::")
            .next()
            .ok_or("missing generated function name")?;
        let bytes = input
            .iter()
            .map(|byte| format!("{byte}u8"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            batch.source,
            "    println!(\"{{}}\", {function}(&[{bytes}]));"
        )
        .map_err(|_| "can't write generated main")?;
    }
    batch.source.push_str("}\n");

    let folder = temp_folder("mir2llvm-fuzz-rt");
    fs::create_dir_all(folder.join("src"))
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    let source = write(&folder.join("src/main.rt"), &batch.source)?;
    let tools = RtTools::discover()?.ok_or(
        "tier2 needs the pinned Rattle toolchain and staged mirtext/join/interpret helpers",
    )?;
    let crate_name = "fuzz_rt";
    let unproved = folder.join("unproved");
    let library_crates = "core,os,access,heap,global,alloc,std";
    let mut build = Command::new(&tools.rattle);
    build
        .arg("build")
        .args([
            "--unproved",
            "--crate-name",
            crate_name,
            "--library-crates",
            library_crates,
            "--output",
        ])
        .arg(&unproved);
    for (name, dependencies) in [
        ("core", ""),
        ("os", "core"),
        ("access", "core,os"),
        ("heap", "core,access,os"),
        ("global", "core"),
        ("alloc", "core,global"),
        ("std", "core,access,alloc,global,heap,os"),
    ] {
        let root = tools.library.join(name).join("src/lib.rt");
        build.arg(format!(
            "{name}={}{}",
            root.display(),
            if dependencies.is_empty() {
                String::new()
            } else {
                format!(",{dependencies}")
            }
        ));
    }
    build.arg(format!("{crate_name}={},core,std", source.display()));
    run_checked(&mut build, "rattle --unproved")?;

    let mir = folder.join("fuzz_rt.mir");
    let core_rti = tools.stdlib.join("crates/core.rti");
    let core_rtc = tools.stdlib.join("crates/core.rtc");
    let std_rti = tools.stdlib.join("crates/std.rti");
    let std_rtc = tools.stdlib.join("crates/std.rtc");
    let mut compile_mir = Command::new(&tools.rattle);
    compile_mir
        .arg("mir")
        .args([
            "--crate-name",
            crate_name,
            "--library-crates",
            library_crates,
            "--output",
        ])
        .arg(&mir)
        .args(["--interface"])
        .arg(&core_rti)
        .args(["--codegen-interface"])
        .arg(&core_rtc)
        .args(["--interface"])
        .arg(&std_rti)
        .args(["--codegen-interface"])
        .arg(&std_rtc)
        .arg(&source);
    run_checked(&mut compile_mir, "rattle MIR generation")?;

    let whole = folder.join("fuzz_rt.whole");
    let mut join = Command::new(&tools.join);
    join.arg(&whole).arg(crate_name);
    for name in ["core", "os", "access", "heap", "global", "alloc", "std"] {
        join.arg(tools.stdlib.join(format!("crates/{name}.rtb")));
    }
    join.arg(&mir);
    run_checked(&mut join, "Rattle MIR join")?;

    let answers = interpret_rt(&tools, &whole, &batch, &folder)?;
    let json = folder.join("fuzz_rt.json");
    let mut program_command = Command::new(&tools.mirtext);
    program_command.arg("program").arg(&whole);
    for export in &batch.exports {
        program_command.arg(export);
    }
    let program_json = command_output(&mut program_command, "mirtext program")?;
    write_bytes(&json, &program_json)?;
    let program = rattle_ir::pkg::program(&program_json)
        .map_err(|error| format!("mirtext wrote an invalid package: {error}"))?;
    validate_tv_program(
        &program,
        &batch.exports,
        &format!("tier2 generated source is {}", source.display()),
    )?;
    let rust = mir2rs::translate(&program, &batch.exports)
        .map_err(|error| format!("mir2rs refused tier2 MIR: {error}"))?;
    run_rt_native(
        &program,
        &rust,
        &batch.exports,
        &batch.inputs,
        &answers,
        &folder,
    )?;
    eprintln!(
        "tier2: checked {} deterministic .rt seeds through rattle, mirtext, interpret, mir2llvm, mir2rs and mir2llvm-tv",
        batch.exports.len()
    );
    Ok(())
}

struct RtTools {
    rattle: PathBuf,
    stdlib: PathBuf,
    library: PathBuf,
    mirtext: PathBuf,
    join: PathBuf,
    interpret: PathBuf,
}

impl RtTools {
    fn discover() -> Result<Option<Self>> {
        let root = find_repo_root()?;
        let mut pins = std::collections::BTreeMap::<String, PathBuf>::new();
        for (name, key) in [("RATTLE_CACHE", "RATTLE_CACHE"), ("STDLIB", "STDLIB")] {
            if let Some(value) = std::env::var_os(name) {
                pins.insert(key.to_owned(), PathBuf::from(value));
            }
        }
        if pins.len() < 2 {
            let output = Command::new(root.join("rattle/snek.sh"))
                .arg("pins")
                .output()
                .map_err(|error| format!("can't discover the pinned Rattle toolchain: {error}"))?;
            if !output.status.success() {
                return Ok(None);
            }
            let pins_text = String::from_utf8_lossy(&output.stdout).into_owned();
            for line in pins_text.lines() {
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                if matches!(key, "RATTLE_CACHE" | "STDLIB") {
                    pins.insert(key.to_owned(), PathBuf::from(value.trim_matches('\'')));
                }
            }
        }
        let Some(cache) = pins.remove("RATTLE_CACHE") else {
            return Ok(None);
        };
        let Some(stdlib) = pins.remove("STDLIB") else {
            return Ok(None);
        };
        let rattle = std::env::var_os("RATTLE_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| cache.join("src/rattle/build/rattle"));
        let helper = |name: &str| {
            std::env::var_os(format!("{}_BIN", name.to_ascii_uppercase()))
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join(format!(".tmp/proofs/{name}")))
        };
        let tools = Self {
            rattle,
            stdlib,
            library: cache.join("src/rattle/library"),
            mirtext: helper("mirtext"),
            join: helper("join"),
            interpret: helper("interpret"),
        };
        let required = [
            &tools.rattle,
            &tools.stdlib,
            &tools.library,
            &tools.mirtext,
            &tools.join,
            &tools.interpret,
        ];
        if required.iter().all(|path| path.exists()) {
            Ok(Some(tools))
        } else {
            Ok(None)
        }
    }
}

fn find_repo_root() -> Result<PathBuf> {
    let mut path =
        std::env::current_dir().map_err(|error| format!("can't get current directory: {error}"))?;
    loop {
        if path.join("rattle/snek.sh").is_file() {
            return Ok(path);
        }
        if !path.pop() {
            return Err("mir2llvm-fuzz must run inside the repository".into());
        }
    }
}

fn run_checked(command: &mut Command, name: &str) -> Result<()> {
    let output = command
        .output()
        .map_err(|error| format!("can't run {name}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{name} failed with {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn command_output(command: &mut Command, name: &str) -> Result<Vec<u8>> {
    let output = command
        .output()
        .map_err(|error| format!("can't run {name}: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "{name} failed with {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<PathBuf> {
    fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(path.to_path_buf())
}

fn interpret_rt(
    tools: &RtTools,
    whole: &Path,
    batch: &RtBatch,
    folder: &Path,
) -> Result<Vec<String>> {
    let mut answers = Vec::with_capacity(batch.exports.len());
    for (index, (export, input)) in batch.exports.iter().zip(&batch.inputs).enumerate() {
        let slice = folder.join(format!("case-{index}.slice"));
        let mut cut = Command::new(&tools.mirtext);
        cut.args(["slice"]).arg(whole).arg(export).arg(&slice);
        run_checked(&mut cut, "mirtext slice")?;

        let mut interpreter = Command::new(&tools.interpret);
        interpreter
            .arg(&slice)
            .arg(export)
            .arg("0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = interpreter
            .spawn()
            .map_err(|error| format!("can't run rattle/interpret: {error}"))?;
        let cases = format!("{}\n", hex(input));
        child
            .stdin
            .take()
            .ok_or("rattle/interpret has no stdin")?
            .write_all(cases.as_bytes())
            .map_err(|error| format!("can't send cases to rattle/interpret: {error}"))?;
        let output = child
            .wait_with_output()
            .map_err(|error| format!("can't collect rattle/interpret output: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "rattle/interpret failed for {export}: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let lines: Vec<String> = String::from_utf8(output.stdout)
            .map_err(|error| format!("rattle/interpret printed non-UTF8 output: {error}"))?
            .lines()
            .map(String::from)
            .collect();
        if lines.len() != 1 {
            return Err(format!(
                "rattle/interpret returned {} answers for {export} (cases {cases:?}, stderr {})",
                lines.len(),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        answers.push(
            lines
                .into_iter()
                .next()
                .ok_or("missing interpreter answer")?,
        );
    }
    Ok(answers)
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn run_rt_native(
    program: &Program,
    rust: &str,
    exports: &[String],
    inputs: &[Vec<u8>],
    oracle: &[String],
    folder: &Path,
) -> Result<()> {
    let target = Target::host().ok_or("tier2 native execution needs a supported host target")?;
    let request = Request {
        exports,
        ..Request::default()
    };
    let checked = Options {
        target,
        is_checked: true,
        is_sanitized: true,
        ..Options::default()
    };
    let optimized = Options {
        target,
        facts: Facts::ALL,
        ..Options::default()
    };
    let o0 = mir2llvm::translate(program, &request, &checked)
        .map_err(|error| format!("tier2 checked -O0 translation failed: {error}"))?;
    let o3 = mir2llvm::translate(program, &request, &optimized)
        .map_err(|error| format!("tier2 -O3 translation failed: {error}"))?;
    let o0_ll = write(folder.join("o0.ll").as_path(), &o0.text)?;
    let o3_ll = write(folder.join("o3.ll").as_path(), &o3.text)?;
    let o0_obj = object(&o0_ll, 0, &checked)?;
    let o3_obj = object(&o3_ll, 3, &optimized)?;
    let harness = write(
        folder.join("main.c").as_path(),
        &c_slice_harness(exports, inputs),
    )?;
    let checked_out = compile_c(folder, &harness, &o0_obj, "checked")?;
    let optimized_out = compile_c(folder, &harness, &o3_obj, "optimized")?;
    let checked_answers = execute(&checked_out)?;
    let optimized_answers = execute(&optimized_out)?;
    if checked_answers != optimized_answers || checked_answers != oracle {
        let report = folder.join("failure.txt");
        let _ = fs::write(
            &report,
            format!(
                "source={}\ninputs={}\noracle={oracle:?}\nchecked={checked_answers:?}\noptimized={optimized_answers:?}\n",
                folder.join("src/main.rt").display(),
                inputs
                    .iter()
                    .map(|input| format!("{}\n", hex(input)))
                    .collect::<String>()
            ),
        );
        return Err(format!(
            "tier2 differential mismatch, report is {}",
            report.display()
        ));
    }
    let rust_answers = run_mir2rs_slices(folder, rust, exports, inputs)?;
    if rust_answers != oracle {
        return Err(format!(
            "tier2 mir2rs differs from the interpreter: {rust_answers:?} != {oracle:?}"
        ));
    }
    Ok(())
}

fn c_slice_harness(exports: &[String], inputs: &[Vec<u8>]) -> String {
    let mut text = String::from(
        "#include <stdint.h>\n#include <stdio.h>\n\ntypedef struct { const uint8_t *ptr; uint64_t len; } FuzzSlice;\n\n",
    );
    for path in exports {
        let _ = writeln!(
            text,
            "extern uint64_t {}(const FuzzSlice *);",
            mir2llvm::symbol(path)
        );
    }
    for (index, input) in inputs.iter().enumerate() {
        let bytes = if input.is_empty() {
            "0".to_string()
        } else {
            input
                .iter()
                .map(|byte| byte.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(text, "static const uint8_t input_{index}[] = {{{bytes}}};");
        let _ = writeln!(
            text,
            "static const FuzzSlice slice_{index} = {{input_{index}, {}ULL}};",
            input.len()
        );
    }
    text.push_str("int main(void) {\n");
    for (index, (path, _input)) in exports.iter().zip(inputs).enumerate() {
        let _ = writeln!(
            text,
            "  printf(\"%llu\\n\", (unsigned long long){}(&slice_{index}));",
            mir2llvm::symbol(path),
        );
    }
    text.push_str("  return 0;\n}\n");
    text
}

fn run_mir2rs_slices(
    folder: &Path,
    generated: &str,
    exports: &[String],
    inputs: &[Vec<u8>],
) -> Result<Vec<String>> {
    let [(_, rt), (_, simd)] = mir2rs::runtime();
    let declarations = exports
        .iter()
        .zip(inputs)
        .enumerate()
        .map(|(index, (_, input))| {
            let bytes = input
                .iter()
                .map(|byte| format!("{byte}u8"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("    let input_{index} = [{bytes}];")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let calls = exports
        .iter()
        .zip(inputs)
        .enumerate()
        .map(|(index, (path, _input))| {
            let function = path.rsplit("::").next().unwrap_or(path);
            format!(
                "    println!(\"{{}}\", unsafe {{ mir::{function}(mir::T0_RefSlice {{ f0: input_{index}.as_ptr() as *mut u8, f1: input_{index}.len() }}) }});"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!(
        "#![allow(unsafe_op_in_unsafe_fn)]\nmod rt {{\n{rt}\n}}\nmod simd {{\n{simd}\n}}\nmod mir {{\n{generated}\n}}\nfn main() {{\n{declarations}\n{calls}\n}}\n"
    );
    let source = write(&folder.join("mir2rs.rs"), &source)?;
    let mut answers = None;
    for (name, flags) in [
        (
            "mir2rs-rt-debug",
            ["-Cdebug-assertions=yes", "-Copt-level=0"],
        ),
        (
            "mir2rs-rt-release",
            ["-Cdebug-assertions=no", "-Copt-level=3"],
        ),
    ] {
        let output = folder.join(name);
        let status = Command::new("rustc")
            .args(["--edition=2024", "-Awarnings"])
            .args(flags)
            .arg(&source)
            .args(["-o"])
            .arg(&output)
            .status()
            .map_err(|error| format!("can't run rustc: {error}"))?;
        if !status.success() {
            return Err(format!("rustc failed for {name} output"));
        }
        let current = execute(&output)?;
        if let Some(previous) = &answers {
            if previous != &current {
                return Err("tier2 mir2rs debug and release outputs differ".into());
            }
        } else {
            answers = Some(current);
        }
    }
    answers.ok_or_else(|| "tier2 mir2rs produced no output".into())
}

struct RtBatch {
    source: String,
    exports: Vec<String>,
    inputs: Vec<Vec<u8>>,
}

impl RtBatch {
    fn new() -> Self {
        Self {
            source: String::new(),
            exports: Vec::new(),
            inputs: Vec::new(),
        }
    }
}

fn rt_module(seed: u64) -> (String, Vec<u8>) {
    let a = splitmix(seed);
    let input = (0..(seed as usize % 7 + 1))
        .map(|index| splitmix(a.wrapping_add(index as u64)) as u8)
        .collect::<Vec<_>>();
    let module = format!(
        "#[total]\npub fn f{seed}(input: &[u8]) -> u64 {{\n    let pair = FuzzPair {{ first: {seed}u8, second: {seed}u32, third: {a}u64 }};\n    let lanes = [pair.first, (pair.second as u8), input.len() as u8, 7u8];\n    let mut value: u64 = pair.third;\n    for byte in input {{ value = value.wrapping_mul(33u64).wrapping_add(*byte as u64); }}\n    value = value.wrapping_add(lanes[input.len() % 4] as u64);\n    let choice = if value & 1 == 0 {{ FuzzChoice::Left(value) }} else {{ FuzzChoice::Right(value) }};\n    match choice {{ FuzzChoice::Left(it) => it.wrapping_add(11), FuzzChoice::Right(it) => it.wrapping_add(13) }}\n}}\n\n"
    );
    (module, input)
}

fn splitmix(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = value;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

struct MirBatch {
    text: String,
    exports: Vec<String>,
    inputs: Vec<u64>,
}

impl MirBatch {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut text = if seed == 0 {
            String::from(
                "type fuzz::Pair { variant(u8, u32, u64) }\n\
                 type fuzz::Nested { variant(u64, u16, u32) }\n\
                 fn fuzz::indirect_callee(_0: u64) -> u64 { let _1: u64 _1 = add.wrapping u64 _0, 29:u64 return _1 }\n\
                 fn fuzz::witness_value() -> u64 { return 23:u64 }\n\
                 impl \"fuzz::First\" { trait fuzz::Step term t0 = u64 part t0 method fuzz::witness_value }\n",
            )
        } else {
            String::new()
        };
        let mut exports = Vec::new();
        let mut inputs = Vec::new();
        for index in 0..FUNCTIONS_PER_SEED {
            let name = format!("fuzz::s{seed}_{index}");
            let input = rng.next();
            text.push_str(&scalar_function(&name, &mut rng, index));
            exports.push(name);
            inputs.push(input);
        }
        Self {
            text,
            exports,
            inputs,
        }
    }
}

fn scalar_function(name: &str, rng: &mut Rng, index: usize) -> String {
    let mut text = String::new();
    let c1 = rng.next();
    let c2 = rng.next();
    let shift = (rng.next() % 63) + 1;
    if index % FUNCTIONS_PER_SEED == 1 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: u8 let _2: u8 let _3: u64\n");
        let _ = writeln!(text, "    _1 = truncating_cast u64 -> u8 _0");
        let _ = writeln!(text, "    _2 = add.wrapping u8 _1, {}:u8", c1 as u8);
        text.push_str("    _3 = cast u8 -> u64 _2\n    return _3\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 2 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: i16 let _2: i16 let _3: u64\n");
        let _ = writeln!(text, "    _1 = truncating_cast u64 -> i16 _0");
        let _ = writeln!(text, "    _2 = sub.wrapping i16 _1, {}:i16", c1 % 30_000);
        text.push_str("    _3 = truncating_cast i16 -> u64 _2\n    return _3\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 3 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: usize let _2: usize let _3: u64\n");
        text.push_str("    _1 = truncating_cast u64 -> usize _0\n");
        let _ = writeln!(
            text,
            "    _2 = rotate_right usize _1, {}:usize",
            shift as usize
        );
        text.push_str("    _3 = cast usize -> u64 _2\n    return _3\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 4 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: f64 let _2: f64 let _3: f64 let _4: u64\n");
        text.push_str("    _1 = 4602678819172646912:f64\n");
        text.push_str("    _2 = add.strict f64 _1, 4602678819172646912:f64\n");
        text.push_str("    _3 = canonical f64 _2\n");
        text.push_str("    _4 = bit_cast f64 -> u64 _3\n    return _4\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 5 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: u64 let _2: u64 let _3: bool\n");
        text.push_str("    _1 = 0:u64\n    _2 = bit_and u64 _0, 7:u64\n");
        text.push_str("    _2 = add.wrapping u64 _2, 1:u64\n    block { loop {");
        text.push_str(" _1 = add.wrapping u64 _1, _2 _2 = sub.wrapping u64 _2, 1:u64 _3 = eq u64 _2, 0:u64 cond _3 { exit 1 } } }\n");
        text.push_str("    return _1\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 6 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    term t0 = fuzz::Pair let _1: t0 let _2: u64 let _3: u64\n");
        text.push_str("    _1 = construct t0.0(1:u8, 2:u32, _0)\n    _2 = extract _1.0.2\n");
        text.push_str("    _3 = add.wrapping u64 _2, 3:u64\n    return _3\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 7 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: non_null let _2: u64\n    with_storage _1: u64 {");
        text.push_str(" store *(_1: u64) = _0 _2 = load *(_1: u64) }\n    return _2\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 8 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str(
            "    let _1: u8 let _2: u16 let _3: u32 let _4: i8 let _5: i16 let _6: i32\n",
        );
        text.push_str("    let _7: u64 let _8: i64 let _9: u128 let _10: i128 let _11: u64 let _12: isize let _13: usize\n");
        text.push_str("    _1 = truncating_cast u64 -> u8 _0\n");
        text.push_str("    _1 = add.saturating u8 _1, 251:u8\n");
        text.push_str("    _2 = truncating_cast u64 -> u16 _0\n");
        text.push_str("    _2 = mul.wrapping u16 _2, 257:u16\n");
        text.push_str("    _3 = truncating_cast u64 -> u32 _0\n");
        text.push_str("    _3 = sub.wrapping u32 _3, 17:u32\n");
        text.push_str("    _4 = truncating_cast u64 -> i8 _0\n");
        text.push_str("    _4 = add.saturating i8 _4, 7:i8\n");
        text.push_str("    _5 = truncating_cast u64 -> i16 _0\n");
        text.push_str("    _5 = mul.wrapping i16 _5, 13:i16\n");
        text.push_str("    _6 = truncating_cast u64 -> i32 _0\n");
        text.push_str("    _6 = sub.wrapping i32 _6, 19:i32\n");
        text.push_str("    _7 = mul.wrapping u64 _0, 3:u64\n");
        text.push_str("    _8 = truncating_cast u64 -> i64 _7\n");
        text.push_str("    _8 = div.strict i64 _8, 3:i64\n");
        text.push_str("    _9 = cast u64 -> u128 _0\n");
        text.push_str("    _9 = div.strict u128 _9, 3:u128\n");
        text.push_str("    _10 = cast u64 -> i128 _0\n");
        text.push_str("    _10 = rem.strict i128 _10, 5:i128\n");
        text.push_str("    _12 = truncating_cast u64 -> isize _0\n");
        text.push_str("    _12 = div.strict isize _12, 3:isize\n");
        text.push_str("    _13 = truncating_cast u64 -> usize _0\n");
        text.push_str("    _13 = add.strict usize _13, 0:usize\n");
        text.push_str("    _11 = truncating_cast u128 -> u64 _9\n");
        text.push_str("    _11 = add.wrapping u64 _11, _0\n    return _11\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 9 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    term t0 = fuzz::Nested\n    let _1: t0 let _2: u64 let _3: u16\n");
        text.push_str("    _1 = construct t0.0(_0, 7:u16, 3:u32)\n");
        text.push_str("    _2 = extract _1.0.0\n    _3 = extract _1.0.1\n");
        text.push_str(
            "    _2 = cast u16 -> u64 _3\n    _2 = add.wrapping u64 _2, _0\n    return _2\n}\n",
        );
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 10 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    term t0 = [u8; 8]\n    let _1: non_null let _2: non_null let _3: u64 let _4: unit let _5: non_null let _6: non_null let _7: i8\n");
        text.push_str("    with_storage _1: t0 { with_storage _2: t0 {\n");
        text.push_str("        _5 = address_of *(_1: t0)\n        _6 = address_of *(_2: t0)\n        _4 = bulk fill_bytes(_5, 165:u8, 8:usize)\n");
        text.push_str("        _4 = bulk copy_nonoverlapping(_6, _5, 8:usize)\n        _4 = bulk copy_bytes(_5, _6, 8:usize)\n        _7 = bulk compare_bytes(_5, _6, 8:usize)\n        store *(_6: u64) = _0\n        _3 = load *(_6: u64)\n    } }\n");
        text.push_str("    return _3\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 11 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    term t0 = simd [u32; 4]\n    term t1 = [u32; 4]\n    let _1: u32 let _2: t1 let _3: t0 let _4: t1 let _5: u32 let _6: u64\n");
        text.push_str("    _1 = truncating_cast u64 -> u32 _0\n    _2 = construct t1.0(_1, 2:u32, 3:u32, 4:u32)\n");
        text.push_str("    _3 = vector from_array _2\n    _3 = vector each_lane add.wrapping u32 _1, _1\n    _4 = vector to_array _3\n");
        text.push_str("    _5 = extract _4.0.0\n    _6 = cast u32 -> u64 _5\n    return _6\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 12 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: non_null let _2: u64\n    _1 = function_pointer fuzz::indirect_callee\n    _2 = call indirect _1(_0)\n    return _2\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 13 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    term t0 = u64\n    term t1 = impl \"fuzz::First\"\n    term t2 = u64\n    let _1: non_null let _2: u64\n    _1 = table_pointer t1\n    with_witness _1: fuzz::Step as t3 {\n        _2 = call method t3.fuzz::Step.0()\n    }\n    _2 = add.wrapping u64 _2, _0\n    return _2\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 14 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: f32 let _2: f32 let _3: u32 let _4: u64\n");
        text.push_str("    _1 = 2143289344:f32\n    _2 = 1065353216:f32\n    _1 = add.strict f32 _1, _2\n    _1 = canonical f32 _1\n    _3 = bit_cast f32 -> u32 _1\n    _4 = cast u32 -> u64 _3\n    return _4\n}\n");
        return text;
    }
    if index % FUNCTIONS_PER_SEED == 15 {
        let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
        text.push_str("    let _1: u64 let _2: u64 let _3: bool\n    _1 = bit_and u64 _0, 3:u64\n    switch _1 { 0 => { _2 = 11:u64 } 1 => { _2 = 13:u64 } 2 => { _2 = 17:u64 } otherwise => { _2 = 19:u64 } }\n    _3 = gt u64 _0, 100:u64\n    cond _3 { _2 = add.wrapping u64 _2, _0 }\n    return _2\n}\n");
        return text;
    }
    let _ = writeln!(text, "fn {name}(_0: u64) -> u64 {{");
    text.push_str("    let _1: u64 let _2: u64 let _3: u64 let _4: u64 let _5: u64\n");
    let _ = writeln!(text, "    _1 = add.wrapping u64 _0, {c1}:u64");
    let _ = writeln!(text, "    _2 = mul.wrapping u64 _1, {c2}:u64");
    let _ = writeln!(text, "    _3 = rotate_left u64 _2, {shift}:u64");
    let _ = writeln!(text, "    _4 = bit_xor u64 _3, _1");
    match index % 4 {
        0 => text.push_str("    _5 = reverse_bits u64 _4\n"),
        1 => text.push_str("    _5 = count_ones u64 _4\n"),
        2 => text.push_str("    _5 = bit_deposit u64 _4, _2\n"),
        _ => text.push_str("    _5 = carryless_mul u64 _4, _2\n"),
    }
    text.push_str("    return _5\n}\n");
    text
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(splitmix(seed))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        splitmix(self.0)
    }
}
