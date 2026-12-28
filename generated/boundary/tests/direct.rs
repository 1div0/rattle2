//! References to arrays and numbers, `NonZero` and `Range`, which a caller passes as Rust has them.

#![expect(
    clippy::reversed_empty_ranges,
    reason = "it asks what an empty range answers"
)]

use boundary::{
    Stride, Window, advance, checksum, clipped, first_nonzero, louder, mirrored, negated, picked,
    reduced, row_mut, strides_number, with_step,
};
use std::num::NonZero;
use std::ops::Range;

fn number(bytes: &[u8]) -> u64 {
    let all = bytes.iter().take(8);
    all.fold(0, |number, &it| (number << 8) | u64::from(it))
}

fn next(number: u64, more: u64) -> u64 {
    number.wrapping_mul(31).wrapping_add(more)
}

/// `checksum`, but Rust reads the block.
fn own_checksum(block: &[u8; 16]) -> u64 {
    let own = block.iter().fold(7, |number, &it| next(number, it.into()));
    assert_eq!(checksum(block), own, "MIR reads another block");
    own
}

fn levels_number(levels: &[i16]) -> u64 {
    let all = levels.iter().map(|&it| u64::from(it as u16));
    all.fold(3, next)
}

/// `Window::number`, but Rust reads the fields.
fn window_number(window: &Window) -> u64 {
    let mut own = next(window.range.start.into(), window.range.end.into());
    if let Some(last) = &window.last {
        own = next(own, u64::from(last.start) * 256 + u64::from(last.end));
    }
    let before = window.clone();
    assert_eq!(window.number(), own, "MIR reads another window");
    assert_eq!(*window, before, "a `&` changed it");
    own
}

/// What `direct_cases` does in Rattle, but each value is Rust's.
fn direct_cases(bytes: &[u8], seen: &mut [bool; 12]) -> u64 {
    let mut block = [0; 16];
    let mut levels = [0; 16];
    let mut rows = std::array::from_fn(|i| std::array::from_fn(|j| (i * 4 + j + 1) as i16));
    let mut state = 1;
    let mut peak = 1.5;
    let (mut strides, mut steps) = (Vec::new(), Vec::new());
    let mut window = Window {
        range: 3..9,
        last: None,
    };
    let mut result = 0;
    let mut rest = bytes;
    while let Some((&byte, more)) = rest.split_first() {
        seen[usize::from(byte % 12)] = true;
        let number = number(more);
        let small = number as u32;
        block[usize::from(byte % 16)] = byte;
        levels[usize::from(byte / 16)] = i16::from(byte) * 100;
        let found = match byte % 12 {
            0 => own_checksum(&block),
            1 => {
                let mut own = levels;
                own.reverse();
                let own = own.map(|it| it.wrapping_mul(3).wrapping_add(byte.into()));
                mirrored(&mut levels, byte.into());
                assert_eq!(levels, own);
                levels_number(&levels)
            }
            2 => {
                let old = advance(&mut state, byte > 100);
                u64::from(old) * 256 + u64::from(state)
            }
            3 => NonZero::new(u32::from(byte) / 12 % 8).map_or(1000, |by| {
                let own = small % by;
                assert_eq!(reduced(&small, by), own);
                own.into()
            }),
            4 => {
                let row = row_mut(&mut rows, byte / 12);
                row[0] = row[0].wrapping_add(byte.into());
                row.rotate_left(1);
                let all = rows.iter().zip([1, 3, 5, 7]);
                all.fold(0, |all, (row, by)| {
                    all ^ levels_number(row).wrapping_mul(by)
                })
            }
            5 => {
                let at = byte / 12;
                let found = picked(&block, at);
                assert!(std::ptr::eq(found, &block[usize::from(at % 16)]));
                (*found).into()
            }
            6 => {
                louder(&mut peak, &f32::from_bits(small), &(byte > 200));
                match peak.is_nan() {
                    true => 1,
                    false => peak.to_bits().into(),
                }
            }
            7 => {
                let numbers = [small / 65536 / 65535, small / 65536 / 256, small % 3];
                let own = numbers.iter().find_map(|&it| NonZero::new(it));
                assert_eq!(first_nonzero(&numbers), own);
                own.map_or(2000, |it| it.get().into())
            }
            8 => {
                let wide = NonZero::new(u128::from(number) << 64);
                match (NonZero::new((number / 2) as i64), wide) {
                    (Some(number), Some(wide)) => {
                        let own = (NonZero::new(-number.get()), NonZero::new(wide.get() << 1));
                        assert_eq!(negated(number, wide), own);
                        let number = own.0.map_or(0, |it| it.get() as u64);
                        number ^ own.1.map_or(5, |it| (it.get() >> 64) as u64)
                    }
                    _ => 3000,
                }
            }
            9 => {
                let range = clipped(small..byte.into(), 1000);
                assert_eq!(range, small.min(1000)..u32::from(byte));
                u64::from(range.start) * 65536 + u64::from(range.end)
            }
            10 => {
                if let Some(step) = NonZero::new(small as u16) {
                    strides.push(Stride { from: byte, step });
                    steps = with_step(steps, step);
                }
                let own = strides.iter().fold(1, |number, it| {
                    next(
                        number,
                        u64::from(it.from) * 65536 + u64::from(it.step.get()),
                    )
                });
                assert_eq!(strides_number(&strides), own);
                assert!(strides.iter().map(|it| it.step).eq(steps.iter().copied()));
                steps
                    .iter()
                    .fold(own, |number, it| next(number, it.get().into()))
            }
            _ => {
                window.shift(small);
                window_number(&window)
            }
        };
        result = next(result, found);
        rest = more;
    }
    next(result, own_checksum(&block)).wrapping_add(window_number(&window))
}

#[test]
fn direct_values_agree_with_the_interpreter() {
    let cases = include_str!("../../../rattle/boundary/mir/cases.txt");
    let mut seen = [false; 12];
    for case in record::cases(cases, "direct_cases") {
        let found = direct_cases(&case.input, &mut seen);
        assert_eq!(found.to_string(), case.answer, "{}", case.line);
    }
    assert_eq!(seen, [true; 12], "the cases don't reach each operation");
}

/// Each reference that MIR gives leads to what the caller has, and lives as long.
#[test]
fn a_part_of_what_the_caller_has() {
    let mut rows = [[0; 4]; 4];
    let start = rows.as_ptr();
    let row = row_mut(&mut rows, 7);
    assert_eq!(std::ptr::from_ref(row), start.wrapping_add(3));
    *row = [1, 2, 3, 4];
    assert_eq!(rows[3], [1, 2, 3, 4]);

    let block: Box<[u8; 16]> = Box::new(std::array::from_fn(|i| i as u8));
    let last = {
        let block = &*block;
        picked(block, 255)
    };
    assert_eq!((*last, std::ptr::eq(last, &block[15])), (15, true));
}

/// Each integer of a `NonZero` at its ends, where a niche or a sign would show.
#[test]
fn nonzero_at_its_ends() {
    let (least, most) = (NonZero::<i64>::MIN, NonZero::<i64>::MAX);
    let (one, wide) = (NonZero::<u128>::MIN, NonZero::<u128>::MAX);
    assert_eq!(negated(least, one), (Some(least), NonZero::new(2)));
    let top = NonZero::new(1 << 127).expect("it isn't zero");
    assert_eq!(negated(most, top), (NonZero::new(-i64::MAX), None));
    assert_eq!(negated(most, wide).1, NonZero::new(u128::MAX - 1));
    assert_eq!(first_nonzero(&[0, u32::MAX]), Some(NonZero::<u32>::MAX));
    assert_eq!((first_nonzero(&[]), first_nonzero(&[0; 9])), (None, None));
    assert_eq!(reduced(&7, NonZero::<u32>::MIN), 0);
    assert_eq!(reduced(&7, NonZero::<u32>::MAX), 7);
}

#[test]
fn a_vec_of_nonzero_keeps_its_block() {
    let mut steps = Vec::with_capacity(10);
    steps.push(NonZero::<u16>::MAX);
    let block = steps.as_ptr();
    let steps = with_step(steps, NonZero::<u16>::MIN);
    assert_eq!((steps.as_ptr(), steps.capacity()), (block, 10));
    assert_eq!(steps, [NonZero::<u16>::MAX, NonZero::<u16>::MIN]);
}

#[test]
fn a_nan_goes_in_and_out() {
    let mut peak = 1.0;
    louder(&mut peak, &f32::NAN, &false);
    assert_eq!(peak, 1.0);
    louder(&mut peak, &f32::NAN, &true);
    assert!(peak.is_nan());
    louder(&mut peak, &f32::INFINITY, &false);
    assert!(peak.is_nan());
}

/// A range can be empty or backwards in both.
#[test]
fn any_range_crosses() {
    let backwards = Range { start: 9, end: 3 };
    assert_eq!(clipped(backwards.clone(), 20), backwards);
    assert_eq!(clipped(0..u32::MAX, u32::MAX), 0..u32::MAX);
    let mut window = Window {
        range: u32::MAX..0,
        last: Some(255..0),
    };
    assert_eq!(window_number(&window), window.number());
    window.shift(1);
    assert_eq!((window.range, window.last), (0..1, Some(1..255)));
}
