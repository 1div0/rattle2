//! The image of `rattle/native_bench`, which works only once Rattle's linker has added the library.

// So that it is linked, for the C in it.
use rattle_native as _;

/// Rattle writes a function for each import of these crates, so `rustc` checks its name and its types.
#[path = "../../../../.tmp/proofs/native_bench.foreign/native_crypto.rs"]
mod native_crypto;
#[path = "../../../../.tmp/proofs/native_bench.foreign/native_bench.rs"]
mod shims;

/// C's half of an empty call. It is C's calling convention that counts, and not the compiler.
#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn snek_nothing_in_c(value: u64) -> u64 {
    value
}

mod rattle {
    use native_bench::Bench;

    unsafe extern "C" {
        pub safe fn snek_nothing(value: u64) -> u64;
        pub safe fn snek_call_c(times: u64) -> u64;
        pub safe fn snek_call_rust(times: u64) -> u64;
        pub safe fn snek_call_rattle(times: u64) -> u64;
        pub safe fn snek_bench_new(coalesces: bool) -> *mut Bench;
        pub safe fn snek_bench_port(bench: &Bench) -> u16;
        pub safe fn snek_bench_seal(bench: &mut Bench);
        pub safe fn snek_bench_open(bench: &mut Bench) -> usize;
        pub safe fn snek_bench_write(bench: &mut Bench) -> bool;
        pub safe fn snek_bench_read(bench: &mut Bench) -> usize;
        pub safe fn snek_bench_aim(bench: &mut Bench, port: u16, runs: u32, run: u32);
        pub safe fn snek_bench_send(bench: &Bench) -> usize;
        pub safe fn snek_bench_make_room(bench: &mut Bench, entries: u32, each: u32);
        pub safe fn snek_bench_receive(bench: &mut Bench, each: u32) -> usize;
    }
}

/// `rustc` hides the names of a shared object that it didn't define, so the benchmarks find them here.
#[unsafe(no_mangle)]
static SNEK_TABLE: native_bench::Table = native_bench::Table {
    nothing_in_c: snek_nothing_in_c,
    nothing: rattle::snek_nothing,
    call_c: rattle::snek_call_c,
    call_rust: rattle::snek_call_rust,
    call_rattle: rattle::snek_call_rattle,
    new: rattle::snek_bench_new,
    port: rattle::snek_bench_port,
    seal: rattle::snek_bench_seal,
    open: rattle::snek_bench_open,
    write: rattle::snek_bench_write,
    read: rattle::snek_bench_read,
    aim: rattle::snek_bench_aim,
    send: rattle::snek_bench_send,
    make_room: rattle::snek_bench_make_room,
    receive: rattle::snek_bench_receive,
};
