//! The Rust that `rattle/hosted/example` calls through its shims.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static LIVE: AtomicUsize = AtomicUsize::new(0);

pub struct Counted(u32);

impl Counted {
    pub fn new(value: u32) -> Self {
        LIVE.fetch_add(1, Relaxed);
        Counted(value)
    }

    pub fn get(&self) -> &u32 {
        &self.0
    }

    pub fn absorb(&mut self, other: Counted) {
        self.0 += other.0;
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Relaxed);
    }
}

/// How many handles nobody has dropped.
pub fn live() -> usize {
    LIVE.load(Relaxed)
}

pub struct Text(String);

impl Text {
    pub fn new(start: &str) -> Self {
        LIVE.fetch_add(1, Relaxed);
        Text(start.into())
    }

    pub fn push(&mut self, more: &str) {
        self.0.push_str(more);
    }

    pub fn push_bytes(&mut self, more: &[u8]) {
        self.0.push_str(std::str::from_utf8(more).expect("UTF-8"));
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Relaxed);
    }
}

pub fn say(line: &str) {
    println!("{line}");
}

pub fn negate(value: i8, flag: &mut bool) -> i8 {
    *flag = !*flag;
    -value
}

pub fn reverse(values: &mut [u16]) {
    values.reverse();
}

/// On x86-64 the slice's address takes the last register, and its length goes on the stack.
#[allow(
    clippy::too_many_arguments,
    reason = "one for each register, and then some"
)]
pub fn spill(
    a: u8,
    b: i16,
    c: u32,
    d: i64,
    e: usize,
    split: &[u8],
    x: f32,
    last: i8,
    y: f64,
) -> bool {
    (a, b, c, d, e, split, x, last, y) == (1, -2, 3, -4, 5, &[6, 7][..], 8.5, -9, 10.5)
}

pub fn narrow(value: i64) -> i16 {
    value as i16
}

pub fn next(letter: char) -> char {
    char::from_u32(letter as u32 + 1).expect("a letter")
}

pub fn half(value: f32) -> f32 {
    value / 2.0
}

pub fn scaled(value: f64, by: isize) -> f64 {
    value * by as f64
}

/// # Safety
/// It reads this many numbers there.
pub fn sum(values: *const u64, count: usize) -> u64 {
    (0..count).map(|at| unsafe { *values.add(at) }).sum()
}

pub fn wide(value: u128) -> u128 {
    value + 1
}
