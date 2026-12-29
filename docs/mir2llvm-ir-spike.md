# mir2llvm-ir spike report

This is a tested implementation spike. Rattle's proof boundary is unchanged. The
new AST printer, typed adapter, runtime bitcode cache, LLVM verifier runs and
timings below are tested artifacts. They are not proof of LLVM lowering or of
the cache's performance on every crate.

## Delivered slice

- 'mir2llvm-ir' is a dependency-free Rust crate with typed LLVM scalar,
  aggregate and pointer types, values, linkage, function parameters, basic
  blocks, binary/load/store/call/control-flow instructions, module flags and
  module attributes.
- 'AttributeSet::parse_line' rejects malformed quoted values. Its canonical
  printer removes only 'target-cpu', 'target-features' and 'tune-cpu'.
  Allocator 'no-builtin-*' attributes remain present.
- 'mir2llvm/src/whole.rs' now uses that typed attribute path for
  'without_processor'. 'emit.rs' constructs the function attribute set through
  the same API.
- 'mir2llvm-tv::llvm::from_ir' converts the typed AST directly to the existing
  validator representation. It does not call the text parser. The validator's
  target semantics and lockstep checker remain separate.
- Hosted builds create a per-target 'runtime.bc' beside the checked
  'runtime.ll'. The runtime C source is target-neutral, while the bitcode is
  necessarily target-specific because its syscall and pointer ABI branches are
  selected by clang. A SHA-256 key includes the runtime source, target triple,
  CPU/features, sanitization, image kind and clang identity. The stamp binds that
  key to the checked text and bitcode hashes, and same-directory renames publish
  completed entries. Cache hits still run 'check_opaque' on the textual witness
  and verify both artifact hashes before use. ThinLTO derives its required
  pre-link summary from the cached bitcode.

The current AST deliberately covers a vertical slice. No production MIR
function is emitted through it yet. Globals, metadata, atomics, aggregate
instructions, declarations with ABI attributes, and the Node/Python/web helper
templates remain represented by the existing emitter.
Unsupported typed constructs fail with their type or construct named.
The text parser remains in place in full, so this spike retires zero parser
lines. The adapter is additive until every instruction family has parity.

## Verifier and adapter checks

The typed 'add' module was formatted to canonical '.ll', accepted by
'opt -passes=verify', and converted to bitcode. The direct adapter and the
existing text parser produced equal target, function, parameter and instruction
representations for that module. A named return type is a negative control and
is rejected by the direct adapter.

The focused checks were:

- 'cargo test -p mir2llvm-ir'
- 'cargo test -p mir2llvm --lib'
- 'cargo test -p mir2llvm --test translate'
- 'cargo check -p mir2llvm-tv'
- the direct-adapter unit test in 'mir2llvm-tv/src/llvm.rs'
- 'opt -passes=verify -disable-output' on the typed vertical slice and linked
  artifacts
- 'just tv rattle/mir2llvm_wide' (73 x86-64 and 74 wasm32 functions validated)
- 'just tv rattle/spike rattle/moq_wire' (11/12 and 7,259/7,260 functions
  validated on x86-64/wasm32, with four unreachable functions in each
  'moq_wire' target)
- 'just tv-unit' (12 unit tests and 68 integration tests, including both
  direct-adapter tests and solver tests)

The crate-level TV subjects use the existing independent text parser. The direct
AST adapter remains a vertical-slice test, so the real-subject runs establish
current SMT validation but do not claim that those subjects have migrated to
the adapter.

## Build measurements

The existing 'just llvm-bench compile --runs 1 --cgus 1,64 moq_wire' lane was
attempted through 'nix develop --command quest gate'. It stopped before printing
rows because this host reports '<not supported>' for the requested perf
instruction/cycle counters. The repository's benchmark therefore cannot provide
its normal counter-backed table here.

The available wall/user/system/peak-RSS measurements were collected with
'/usr/bin/time' on the same x86-64 host and LLVM 23.1.6. They are single-run
smoke measurements.

| operation | wall | user | sys | peak RSS |
| --- | ---: | ---: | ---: | ---: |
| 'mir2llvm' emit of one 'moq_wire' export | 0.44 s | 0.34 s | 0.09 s | 155,008 KiB |
| hosted 'moq_wire', 1 unit, '-O3' | 18.78 s | 18.07 s | 0.39 s | 175,516 KiB |
| hosted 'moq_wire', 64 units, '-O3' | 4.45 s | 52.80 s | 4.43 s | 392,104 KiB |
| runtime 'clang -S -emit-llvm' | 0.08 s | 0.05 s | 0.03 s | 103,256 KiB |
| 'opt' text parse to bitcode | 0.02 s | 0.01 s | 0.00 s | 56,344 KiB |
| 'llvm-link' with textual runtime | 0.20 s | 0.17 s | 0.02 s | 51,880 KiB |
| 'llvm-link' with bitcode runtime | 0.20 s | 0.17 s | 0.02 s | 51,368 KiB |
| 'opt default<O3>' after text link | 2.65 s | 2.52 s | 0.06 s | 85,272 KiB |
| 'opt default<O3>' after bitcode link | 2.71 s | 2.58 s | 0.05 s | 87,124 KiB |
| 'llc -O3' after text link | 0.77 s | 0.73 s | 0.02 s | 89,360 KiB |
| 'llc -O3' after bitcode link | 0.73 s | 0.67 s | 0.03 s | 89,216 KiB |

The optimized bitcode and objects from the text and bitcode link paths were
byte-identical in this sample. The runtime-only comparison does not measure the
program IR's full text parse and disk-write share, and the perf-backed benchmark
was unavailable. The 20% threshold is therefore not established by this table.
The decision below is a conservative NO-GO for adding 'libLLVM', pending a
perf-counter-capable run with per-stage measurements.

## Decisions

1. **Full 'mir2llvm' plus 'mir2llvm-tv' migration: NO-GO for this PR.**
   The typed syntax boundary and direct adapter are useful, but the current
   vertical slice does not yet cover all globals, metadata, atomics, aggregate
   operations and ABI helper templates. Retiring the text parser now would
   widen the unvalidated surface. Continue with incremental instruction-family
   migrations after each family has direct-adapter parity and an LLVM verifier
   check.
2. **In-process 'libLLVM': NO-GO for this PR, with the 20% threshold
   unresolved.** The runtime-only text-vs-bitcode link, optimization and codegen
   paths differ by at most the noise of these single runs, but they do not cover
   the program IR's full formatting, disk-write and parse costs. Keep subprocess
   boundaries until a perf-counter-capable host supplies the requested per-stage
   'moq_wire' table.

## Claim boundary

- **Proven by Rattle:** the pinned 64-bit Rattle MIR and its existing AnTT
  contracts. This spike changes no Rattle proof.
- **SMT-validated by 'mir2llvm-tv':** only the crates and instruction families
  covered by the existing checker. The direct adapter test checks syntax
  conversion parity, not a new SMT proof.
- **Tested only:** typed AST construction and printing, direct adapter
  conversion, LLVM verifier acceptance, runtime bitcode caching and the
  measurements above.
