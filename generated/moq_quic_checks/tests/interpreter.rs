//! Compares the translation with the answers of Rattle's interpreter, which `just mir` wrote.

const CASES: &str = include_str!("../../../rattle/moq_quic_checks/mir/cases.txt");

record::agree! { CASES, moq_quic_checks: pair_cases wire_cases flow_cases rule_cases }

/// Less says which `return` of `rattle/moq_quic_checks/src/{cases,flow,rules}.rt` it was.
const WRONG: u64 = 100;

/// Fewer with debug checks, which take 20 times as long.
const COUNT: u32 = if cfg!(debug_assertions) { 100 } else { 2000 };

/// So many random scripts, whose length is below `most`.
fn scripts(seed: u64, most: u64, each: impl Fn(&[u8]) -> u64) {
    let mut state = seed;
    let mut next = || {
        // SplitMix64
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut it = state;
        it = (it ^ (it >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        it = (it ^ (it >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        it ^ (it >> 31)
    };
    let count = std::env::var("SCRIPTS").map_or(COUNT, |it| it.parse().expect("a number"));
    for _ in 0..count {
        let len = next() % most;
        let script: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        let hash = each(&script);
        assert!(hash >= WRONG, "{hash} from {script:?}");
    }
}

/// Two sessions over random networks, with random limits. A failure also means that a group didn't arrive as it was written, or that a
/// connection ended for no reason.
#[test]
#[cfg_attr(miri, ignore = "the recorded cases are enough")]
fn any_group_arrives() {
    scripts(41, 120, moq_quic_checks::pair_cases);
}

/// A client that says anything, on streams that it ends, resets and stops whenever.
#[test]
#[cfg_attr(miri, ignore = "the recorded cases are enough")]
fn any_client_is_borne() {
    scripts(42, 300, moq_quic_checks::wire_cases);
}

/// Groups one at a time, of which none may be missing, and datagrams, of which none is missing on a network that loses none.
#[test]
#[cfg_attr(miri, ignore = "the recorded cases are enough")]
fn any_group_and_datagram_arrives() {
    scripts(43, 90, moq_quic_checks::flow_cases);
}

/// Nothing may follow a SETUP, and no group keeps an answer waiting.
#[test]
#[cfg_attr(miri, ignore = "the recorded cases are enough")]
fn each_rule_holds() {
    scripts(44, 14, moq_quic_checks::rule_cases);
}
