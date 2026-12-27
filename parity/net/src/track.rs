//! Records and compares the scripts of `rattle/moq_track`.

use rand::SeedableRng;
use rand_pcg::Pcg64Mcg;

use crate::run;
use crate::scripts::TRACK;

/// What random scripts rarely do.
const RARE: [(&str, &str); 7] = [
    // A route that fails a group for good.
    (
        "moves",
        "0000040006000e00040006000e00040006000e00040006000e000000",
    ),
    // A group that comes back below one that is gone.
    ("late", "2d0000000000000000002a0000100a00ce90"),
    // Group 1 aborts, starts again at 1 and reaches 2. Reader 0's one-tick budget for group 0 expires.
    ("late", "80000000010000000a00030005100c00"),
    // One that comes back while the reader is before it, and is too late then: https://github.com/kixel-ai/rattle2/issues/221
    (
        "late",
        "9f00a4000000000058a7d64cca00a22a0000855ae3ee7a00000075e9c3003911c300ca007d06",
    ),
    // One that comes back after a subscription was given the next.
    ("wanted", "0000000000000c4c00001f0009050d000301"),
    // Group 2 starts again at its key and advances the live edge. https://github.com/kixel-ai/rattle2/issues/518
    ("wanted", "00000000e800c2815900f300c5c79c590000000055f7"),
    // The same group starts again at 3 instead of 2. Its frames cannot advance the edge.
    ("wanted", "00000000e800c2915900f301c5c79c590000000055f7"),
];

pub fn record() {
    let mut random = Pcg64Mcg::seed_from_u64(10);
    run::print(&mut random, &TRACK, 160, 90);
    for (wanted, script) in RARE {
        let script = run::unhex(script);
        for (name, real, _) in TRACK.iter().filter(|it| it.0 == wanted) {
            let answer = run::mix(1, &real(&script));
            println!("{name}_cases {} {answer} keep", run::hex(&script));
        }
    }
}

pub fn compare(count: u64) {
    // moq-net's constants are in ours, so nothing else would say that they changed.
    let costs = moq_net::open::cached::costs();
    assert_eq!(costs, [1728, 72, 160, 104, 48, 12 << 15]);
    // Each script of `ahead` fills a frame of 4 MiB, so it takes a hundred times as long as the others.
    let (long, short): (Vec<_>, Vec<_>) = TRACK.iter().partition(|it| it.0 == "ahead");
    run::fuzz(&short, count, 160);
    run::fuzz(&long, count / 32, 160);
}
