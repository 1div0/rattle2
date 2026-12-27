use super::FactKey::{Address, Constant, Local, Storage, Unknown};
use super::{Binary, Facts, Mode, Sum};
use crate::{ops, vars::Vars};
use rattle_ir::syntax::Int;

#[test]
fn overwriting_a_part_invalidates_only_facts_that_read_it() {
    let mut facts = Facts::default();
    let [pointer, count, storage] = [Local(0, 0), Local(0, 1), Storage(0, 0)];
    let [address, next] = [Local(1, 0), Local(2, 0)];
    let var = Vars::default().fresh();
    facts.sets(&[storage], &[count], None);
    facts.sets(&[address], &[Address], Some(Sum::address(pointer, var)));
    let sum = facts.apply(Binary::Add(Mode::Strict), address, storage);
    facts.sets(&[next], &[Unknown], sum);
    assert_eq!(facts.sum(next).terms, [(count, 1)]);
    assert_eq!(facts.sum(next).base, Some((pointer, var)));

    facts.sets(&[count], &[Constant(0)], None);
    assert_eq!(facts.first(storage), storage);
    assert_eq!(facts.sum(next).base, None);
    assert_eq!(facts.sum(address).pointer(), Some((pointer, var)));
    facts.sets(&[pointer], &[Unknown], None);
    assert_eq!(facts.sum(address).pointer(), None);
    assert_eq!(facts.first(address), address);
}

#[test]
fn only_signed_all_ones_is_a_negative_byte_count() {
    let bits = u128::from(u64::MAX);
    let signed = Constant(ops::integer(Int::I64, bits).unwrap().1);
    let unsigned = Constant(ops::integer(Int::U64, bits).unwrap().1);
    let mut facts = Facts::default();
    facts.fix(Local(0, 0), None, signed);
    facts.fix(Local(1, 0), None, unsigned);
    facts.clear();
    assert_eq!(facts.sum(Local(0, 0)).more, -1);
    assert_eq!(facts.sum(Local(1, 0)).terms, [(Local(1, 0), 1)]);
}
