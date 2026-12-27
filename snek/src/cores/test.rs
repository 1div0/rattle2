use super::*;
#[test]
fn a_failed_interpretation_returns_its_core() {
    let mut cores = Cores::new(2).unwrap();
    assert!(using::<()>(&cores.pipe, || anyhow::bail!("failed")).is_err());
    cores.pipe.write_all(b"!").unwrap();
    let mut bytes = [0; 3];
    cores.pipe.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"..!");
}
