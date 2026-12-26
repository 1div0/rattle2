# The runner in Rattle

<!-- proven -->
| Claim | How we know |
|---|---|
| `snek_runner` has no undefined behavior | **Proven** by Rattle, about its MIR, given [two axioms](snek_runner.verdict.axioms) about its C |
| Where `SNEK_RUNNER` names [`snek_runner`](#the-runner-in-rattle), that decides with those crates, about the files that it reads and the steps that it starts itself. It says what the Rust `snek` does of every crate here, and calls no plan that lies `proven` | **Tested**, [in detail](#the-runner-in-rattle). That it is safe is proven, given two axioms about its C |
<!-- /proven -->

[`snek_runner`](.) is an x86-64 program of [the six crates](../snek_ledger/README.md#the-ledger-in-rattle), which decides in the place of the Rust. It is off by default. To use it:

```sh
just prove snek_runner
cp .tmp/proofs/snek_runner ~/snek_runner
SNEK_RUNNER=~/snek_runner just prove snek_plan
```

The Rust `snek` still reads each `snek.toml`, plans the steps, keeps the files of the cache and prints. It gives its plan to the runner, which believes none of it. The runner reads and hashes the crates, finds in their bytes which declare foreign code, checks each input of a step before the step reads it, starts each sandbox, hashes what comes out, writes and reads the receipts, and settles each claim. If the plan claims what its steps can't show, both exit with 2. The Rust still makes up its own mind, and `snek` stops if the two differ.

**What is proven** is all that [the plan's check](../snek_plan/README.md#the-plan-in-rattle), [the schedule](../snek_schedule/README.md#the-schedule-in-rattle) and [the standing](../snek_standing/README.md#the-standing-in-rattle) say of their arguments, and that the runner's own code has no undefined behavior. Its verdict is `conditional` on [two axioms](snek_runner.verdict.axioms) about [its C](process.c), which starts a process and waits for it.

**What is only tested** is all that lies between those crates and the machine: that the runner hands them the files as they are and says what they answer, its sandbox, its receipts and that C.

| [`test_runner.sh`](../test_runner.sh) | Has |
|---|---|
| [A planner that lies](../../snek/src/runner/test.rs) about crates that Rattle proves | It omits a file, says that only the program has it, swaps a hash, hides an `extern`, passes a trial off as a proof, or plans before an edit. The runner says `Wrong` each time, or that the step failed. A script to run outside of the sandbox that nobody asked for ends it before any step |
| `snek status --json` of every crate here | The same bytes from both |
| [The C](process_test.c) | Each part of both axioms that one process can try, with AddressSanitizer |

`just test-runner` also runs all of [`test.sh`](../test.sh) and [`test_external.sh`](../test_external.sh) with it.

| It trusts | For |
|---|---|
| Whoever asks | Which crates a claim is about, where they are, what each uses, and the `[foreign]` of a program. It takes these from the Rust, which reads them in each `snek.toml` |
| The Rust `snek` | That it prints what the runner said, and [adds the condition of `[c.imports]`](../snek_standing/README.md#the-standing-in-rattle) |
| The host | `bwrap`, `git`, what is in `/nix/store`, and the unpacked standard library, whose folder has its hash as its name. It does hash the compiler |
| The cache | That a receipt there is of a step that ran. A hash finds damage, not a lie |

**It is off by default because small runs are slower,** all with nothing to prove again. The native runner also reruns unchanged `--check` commands so it can verify the compiler and settle the plan:

| | Rust | `snek_runner` |
|---|---|---|
| `prove`, 1,863 steps | 2.0 to 2.2 s | 2.1 s |
| `prove snek_plan`, 19 steps | 0.13 s | 0.27 s |
| `status` | 0.21 s | 0.36 s |

Most of that is the SHA-256 of Rattle's compiler, 112 MB, which takes 0.2 s in Rattle. The Rust uses the CPU's instructions for it, which Rattle's library doesn't offer. [What is left](../../quest/m12/snek-native-rattle.md) is to make it the default.
