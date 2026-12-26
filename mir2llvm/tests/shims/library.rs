//! What `rattle shims` wrote, and what our program needs besides, as a static library.

#[path = "example.rs"]
mod shims;

/// Says what is left, in Rust's way, whose standard output has a buffer of its own.
#[unsafe(no_mangle)]
extern "C" fn finish() {
    println!("{} are left", facade::live());
}

#[unsafe(no_mangle)]
extern "C" fn answer(seed: u64, value: u64) {
    println!("{seed}: {value}");
}
