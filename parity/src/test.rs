use super::scripts::fuzz;
use std::sync::Mutex;

#[test]
fn fuzz_compares_every_script_on_both_sides() {
    static CALLS: [Mutex<Vec<Vec<u8>>>; 4] = [
        const { Mutex::new(Vec::new()) },
        const { Mutex::new(Vec::new()) },
        const { Mutex::new(Vec::new()) },
        const { Mutex::new(Vec::new()) },
    ];

    fn echo<const SIDE: usize>(input: &[u8]) -> Vec<u8> {
        CALLS[SIDE].lock().unwrap().push(input.to_vec());
        input.to_vec()
    }

    for count in [0, 1, 2, 3, 15_625, 15_626] {
        for calls in &CALLS {
            calls.lock().unwrap().clear();
        }
        fuzz(
            &[
                ("first", echo::<0>, echo::<1>),
                ("second", echo::<2>, echo::<3>),
            ],
            count,
            160,
        );
        for pair in CALLS.chunks(2) {
            let mut real = pair[0].lock().unwrap().clone();
            let mut port = pair[1].lock().unwrap().clone();
            assert_eq!(real.len() as u64, count);
            assert_eq!(port.len() as u64, count);
            real.sort();
            port.sort();
            assert_eq!(real, port);
        }
    }
}
