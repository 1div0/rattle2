use super::{Keeper, reset_key, sample};

#[test]
fn a_rejected_draw_is_drawn_again() {
    // 2^64 is 1 modulo 3 and 5, and 2^63 - 1 modulo 2^63 + 1.
    for (high, rejected, taken, expected) in [
        (2, &[0, 0, 0][..], 1, 1),
        (4, &[0], u64::MAX, 0),
        (
            1 << 63,
            &[0, 1, (1 << 63) - 2],
            (1 << 63) - 1,
            (1 << 63) - 1,
        ),
        // No number favors a power of two, or all of 2^64.
        (0, &[], 7, 0),
        (7, &[], 0, 0),
        (u64::MAX, &[], 0, 0),
    ] {
        let mut draws = rejected.iter().copied().chain([taken]);
        let drawn = sample(high, || draws.next().ok_or("too many draws"));
        assert_eq!(drawn, Ok(expected), "up to {high}");
        assert_eq!(draws.next(), None, "up to {high}");
    }
}

#[test]
fn a_draw_that_fails_is_not_repeated() {
    for high in [2, u64::MAX] {
        let mut draws = 0;
        let drawn = sample(high, || {
            draws += 1;
            Err::<u64, _>("no entropy")
        });
        assert_eq!((drawn, draws), (Err("no entropy"), 1));
    }
}

#[test]
fn a_derived_reset_key_is_wiped() {
    let mut key = [0xaa; 32];
    let signs = reset_key(&[2; 32], &mut key).expect("a key");
    assert_eq!(key, [0; 32]);
    let keeper = Keeper::new(&[1; 64], &[2; 32], 1);
    let mut signature = [0; 32];
    assert!(keeper.sign(b"id", &mut signature));
    rind::hmac::verify(&signs, b"id", &signature).expect("the same key");
    // The empty room isn't what it signs with.
    let empty = rind::hmac::Key::new(&rind::hmac::HMAC_SHA256, &key);
    assert!(rind::hmac::verify(&empty, b"id", &signature).is_err());
}
