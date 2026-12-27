// `shims.rs` puts what follows the `extern` block of `rattle/hosted/example` after this, so that `rustc` compiles the same program.
#![allow(warnings)]

use facade::{Counted, Text};
use facade::{half, live, narrow, negate, next, reverse, say, scaled, spill, wide};

fn counted(value: u32) -> Counted {
    Counted::new(value)
}

fn get(counted: &Counted) -> &u32 {
    counted.get()
}

fn absorb(counted: &mut Counted, other: Counted) {
    counted.absorb(other)
}

fn new_text(start: &str) -> Text {
    Text::new(start)
}

fn push(text: &mut Text, more: &str) {
    text.push(more)
}

fn push_bytes(text: &mut Text, more: &[u8]) {
    text.push_bytes(more)
}

fn as_str(text: &Text) -> &str {
    text.as_str()
}

fn as_bytes(text: &Text) -> &[u8] {
    text.as_bytes()
}

fn sum(values: *const u64, count: usize) -> u64 {
    unsafe { facade::sum(values, count) }
}

fn main() {
    for seed in SEEDS {
        println!("{seed}: {}", run(seed));
    }
    println!("{} are left", live());
}
