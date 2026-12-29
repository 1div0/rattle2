# mir2llvm-ir

A dependency-free typed syntax boundary for the LLVM IR emitted by mir2llvm.
It owns the canonical .ll printer and the module-level attribute parser used
to remove processor-specific attributes without rewriting arbitrary text.

The AST is intentionally a vertical slice for the milestone spike. It supports
scalar, aggregate and pointer types, values, linkage, functions, basic blocks,
binary/load/store/call/control-flow instructions, module flags and attributes.
Unsupported constructs are rejected by the direct mir2llvm-tv adapter and
remain on the existing emitter path until they have parity tests.

Known checks include cargo test -p mir2llvm-ir, LLVM verifier acceptance of a
canonical typed module, and direct-adapter parity against the independent
mir2llvm-tv text parser. These checks test the translator and printer.
Rattle's proof covers only the pinned MIR that feeds the translator.
