# Developing rattle2

## Was it painful?

Less than we expected. Proving `sum` and compiling our Rattle tools both worked on the first try, and MIR maps to Rust almost line by line. What it cost:

- **The toolchain.** Anthropic publishes no compiler, and building it took 2 hours and 10 minutes on 24 cores. [Others got the same file](https://github.com/anthropics/rattle/issues/13), byte for byte. Each user then has to prove the standard library too. We did both once, and `just toolchain` downloads the result. For ARM64 Linux, [`mir2llvm` compiled it](proving.md#the-arm64-bundle).
- **The sandbox.** `snek` runs the pinned trusted compiler directly in a fresh Rust-staged directory with read-only inputs and a cleared environment. This catches accidental relative dependencies and prevents store mutation. It is not an OS mount namespace. `rattle/sandbox.sh` keeps `bwrap` for untrusted corpora and FHS builds.
- **Generics.** Even `bytes.len()` is a call to a generic function, so the translator has to make an instance for each type, and work out which `impl` it uses.
- **The boundary.** Most of what a proof takes for granted isn't in the MIR, so `mirtext` takes it from what the compiler resolved, and only what that leaves out, such as a parameter's name, from the source.

## Development

```bash
nix develop --command just ci   # every check, which on x86-64 and ARM64 Linux proves with Rattle what changed
just toolchain                  # get the pinned Rattle and its proven standard library, then bootstrap the runner
just wait                       # prove rattle/wait, and run it
just hls                        # prove rattle/hls, and run it
just ffi-measure                # measure what TypeScript and Python cost: the .wasm's size, calls, copies and times
just ffi-bench                  # time the same calls from Rust
just snek-ffi-kotlin            # test direct JNI on HotSpot
just snek-ffi-kotlin-android    # run the same tests on the API 36 emulator with KVM
just snek-ffi-kotlin-measure    # time the rust2 workloads and Kotlin on HotSpot, or pass android for ART
just snek-ffi-python            # test the Python that `snek ffi` writes, or name some crates and tests
just snek-ffi-python-measure    # time the same calls through that and through rust2's Python, and count copies
just snek-ffi-javascript        # test what `snek ffi` writes for Node, Bun, Deno and React Native, or name one part: replay, misuse, consumer
just snek-ffi-javascript-measure # time the same calls through that, rust2's binding and WebAssembly, count copies, and size the addons
just snek-ffi-app make          # build an app of React Native's with the same tests. `android` runs them in an emulator, and `ios` in a simulator on a Mac
just ffi-js                     # compare the same calls with moq's own TypeScript, and list how that differs (needs the network)
just fanout                     # prove rattle/fanout, and run it
just native-ffi                 # prove rattle/native_ffi, given its axioms, and run it
just native-ffi-bench bench     # time calls between Rattle and foreign code beside Rust alone, or count instructions (sim)
just lockdown                   # prove rattle/lockdown, and let Linux refuse what its probe tries after it
just native-moq                 # prove rattle/native_ffi, and have moq's own client talk to its image
just native-relay               # prove rattle/native_relay, compile it at -O3, and test it over loopback
just native-relay-bench         # compare its instructions and time for each frame with the same cores through mir2rs and rustc
just cancellation-sim           # prove rattle/cancellation, compare its two receivers, and count the instructions of each
just relay-test                 # test groups of many frames in moq's relay with either design in it
just relay-process              # count a real moq-relay's instructions for each frame with each, over QUIC, 20 minutes
just snek-bench                 # time what snek's kernel in Rattle decides of 500 crates
just thread-costs               # count what it costs to wake, to reply, to share and to keep something for each thread
just worker-measure heap 2048   # print what an engine per worker and moq's shared track hold, or how old messages get (latency 50 1 2048)
just stand-ins                  # regenerate and test the kio and rand_pcg stand-ins
just flate-native               # count the DEFLATE codec's instructions and cycles through mir2rs and as Rattle compiles it at -O3
just drift                      # list what changed in moq and kodecs since we ported it, or since we ported some crates
just mir                        # prove what we ship as Rust again, keep its MIR, and rewrite the MIR's hashes and the answers (or name a crate, to do that for it and for each program on it whose MIR is older: just mir kio. `--upload` uploads it too)
just upload                     # upload the MIR that this host proved, for hosts without Rattle
just fetch                      # get the MIR that this host lacks
just parity moq_wire            # compare a port with what it was ported from, on random inputs, or all of them without a name
just record moq_wire            # pick a crate's cases again, and record what the original answers to them, for `just mir` and `just ci` to compare with
just size                       # compare how many bytes the translated crates and those they port add to a wasm32 program
just msf-js                     # list where moq's own Rust and TypeScript differ on random MSF catalogs (needs the network)
just track-js                   # give moq's own TypeScript the scripts of a track, beside moq-net (needs the network)
just json-js                    # list where moq's own Rust and TypeScript send other frames of the same values (needs the network)
just kodecs-syntax-streams      # compare the H.264 parser with kodecs' own on ITU-T's conformance streams
just h264-cabac release         # test the CABAC engine inside kodecs-h264, with all conformance streams (debug, release or asan)
just opus-range release         # test the range decoder inside kodecs-opus (debug, release or asan), or count its instructions (sim)
just route-algebra              # translate the rule and cases of kixel-net's Agda proof again, which `just prove` checks
just mux-tests                  # run moq-mux's own jitter tests with the port beside the real buffer
just webrtc-lockstep            # run moq-webrtc's own tests with the port beside it, handshakes included
just hls-export-tests           # run moq-hls's own tests and random broadcasts with the port beside each rendition
just comb release               # test the comb filter inside kodecs-opus (debug, release or asan), or time it (sim or bench)
just rs spike                   # write the Rust that a crate's build makes to .tmp/generated/spike, to read it
just js moq_auth moq_route      # compile one web package in .tmp/js
just gc-bench                   # compare the WebAssembly GC of mir2wasmgc with mir2llvm's and mir2rs's for wasm32 and with moq/js (web: MoQ's loops through streams and WebCodecs)
just mir2wasm                   # prove the compiler to WebAssembly, and rewrite and test its modules
just mir2wasm-bench             # compare it with mir2rs, rustc and LLVM
just llvm                       # compare the objects of mir2llvm with Rattle's interpreter
just llvm-web                   # run mir2llvm's web packages for wasm32 in Node, Bun and Chromium against Rattle's interpreter
nix develop .#tv --command cargo run -p mir2llvm-tv # check each function that mir2llvm writes against its MIR, with Z3 and Bitwuzla
just c c_abi_models             # make a shared and a static library that C calls, of proven MIR and with no Rust. `--target all` makes it for each platform, and `--debug` writes what debuggers need
just lines c_abi_models         # write where each statement of its MIR is in the source, for `--debug`. Only on Linux
just platforms                  # run C programs with it on each platform that this host has
just android                    # run them on Android in the SDK's emulator, a download of some GB
just c cpython_models           # do that for a library that CPython loads
just llvm-bench run             # compare its code with mir2rs's and Rattle's, or with `compile`, its builds
just first-programs             # translate Rattle's first programs, and compare what they print
just mir2rs-corpus              # run Rattle's own tests and random programs through mir2rs, and compare them with its interpreter
just mir2rs-third-party         # do the same with programs that others wrote, from GitHub
just third-party-prove          # prove those programs, with no axiom
just third-party-tests          # run their own tests on the proven executables
just crypto-check               # compare their cryptography with Wycheproof, rind, aws-lc and rustls
just crypto-bench               # time it against rind and aws-lc
just test                       # test the Rust of all crates on each target that this host runs
just test slab --target asan    # do that for one crate on one target
just miri                       # look for undefined behavior and leaks with Miri, in each crate that didn't pass before
just miri -E 'package(slab)'    # do that for one crate or for tests by name, whatever passed before
just test-prove                 # test `snek` on true and false contracts, and with a damaged cache
just test-external              # test it on a crate that uses those of other repositories
just stdlib                     # prove the standard library from source instead, which takes minutes
just stdlib32                   # see what fails of it for pointers of 32 bits
just stdlib32-programs spike    # print which functions of a program are proved only for 64 bits
just bootstrap                  # build the compiler from source instead, which takes hours
just on azure-x64 bootstrap     # run one on a copy on another host, where its results stay
```

Rattle is [pinned](../snek.toml) to one commit. For trusted proof steps, [`snek`](../snek/src/sandbox.rs) uses a fresh relative staging directory, read-only declared inputs and a cleared environment. It does not provide an OS mount namespace, so deliberate absolute host reads remain outside this boundary. [Our scripts](../rattle/sandbox.sh) use networkless `bwrap` for untrusted corpora. The compiler and standard library builds use a separate Nix root and can download dependencies. The shared pinned files stay in `~/.cache/rattle2`.
