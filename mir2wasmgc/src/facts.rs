//! What is known of variables until something sets them again. Rattle's library does some arithmetic on addresses, and takes
//! the sizes of memory in bytes. Here a pointer is a block and an index, so this has to know which sums those numbers are.

use crate::vars::Var;
use rattle_ir::syntax::{Binary, Mode};
use rattle_ir::types::Id;
use std::collections::HashMap;

#[cfg(test)]
mod test;

/// Identifies a value on both walks, before the emitter has assigned Wasm locals.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum FactKey {
    /// A flow variable and its part.
    Local(usize, usize),
    /// A plain storage's MIR local and its part.
    Storage(usize, usize),
    /// Includes unsigned 64-bit literals that don't fit in a signed byte count.
    Constant(i128),
    /// A raw pointer literal with no backing memory, including null.
    Dangling(i64),
    /// Only the sum identifies the pointer. A block has no numeric address.
    Address,
    #[default]
    Unknown,
}

impl FactKey {
    fn number(self) -> Option<Sum> {
        let Self::Constant(value) = self else {
            return None;
        };
        Some(Sum {
            more: value.try_into().ok()?,
            ..Sum::default()
        })
    }
}

/// Some variables times a number each, and a number more.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum {
    /// The pointer whose address is in the sum and what it leads to.
    pub base: Option<(FactKey, Var)>,
    pub terms: Vec<(FactKey, i64)>,
    pub more: i64,
    /// The type whose size is in it. A number of bytes that comes of that is one of such values.
    pub of: Option<Id>,
}

/// A sum of more than this many variables is just a variable of its own.
const MAX_TERMS: usize = 4;

impl Sum {
    pub fn address(pointer: FactKey, var: Var) -> Sum {
        Sum {
            base: Some((pointer, var)),
            ..Sum::default()
        }
    }

    fn plus(mut self, other: Sum, sign: i64) -> Option<Sum> {
        if other.base.is_some() {
            // One address less another is a distance, for which there is an intrinsic.
            if self.base.is_some() || sign < 0 {
                return None;
            }
            self.base = other.base;
        }
        self.of = self.of.or(other.of);
        self.more = self.more.checked_add(other.more.checked_mul(sign)?)?;
        for (key, times) in other.terms {
            let times = times.checked_mul(sign)?;
            match self.terms.iter_mut().find(|it| it.0 == key) {
                Some(it) => it.1 = it.1.checked_add(times)?,
                None => self.terms.push((key, times)),
            }
        }
        self.terms.retain(|it| it.1 != 0);
        (self.terms.len() <= MAX_TERMS).then_some(self)
    }

    fn times(mut self, factor: i64) -> Option<Sum> {
        if self.base.is_some() {
            return None;
        }
        self.more = self.more.checked_mul(factor)?;
        for it in &mut self.terms {
            it.1 = it.1.checked_mul(factor)?;
        }
        self.terms.retain(|it| it.1 != 0);
        Some(self)
    }

    fn is_number(&self) -> bool {
        self.base.is_none() && self.terms.is_empty()
    }

    /// The pointer whose address this is, and no other number.
    pub fn pointer(&self) -> Option<(FactKey, Var)> {
        match self.terms.is_empty() && self.more == 0 {
            true => self.base,
            false => None,
        }
    }

    fn mentions(&self, key: FactKey) -> bool {
        self.base.is_some_and(|(base, _)| base == key) || self.terms.iter().any(|it| it.0 == key)
    }
}

#[derive(Default)]
pub struct Facts {
    /// Variables that are copies of others, or constants.
    copies: HashMap<FactKey, FactKey>,
    sums: HashMap<FactKey, Sum>,
    /// Those of variables that are only ever set to one constant.
    fixed: HashMap<FactKey, Sum>,
}

impl Facts {
    /// Notes that a variable never has another value than this number.
    pub fn fix(&mut self, key: FactKey, sum: Option<Sum>, value: FactKey) {
        if let Some(sum) = sum.or_else(|| value.number()).filter(Sum::is_number) {
            self.fixed.insert(key, sum);
        }
    }

    pub fn clear(&mut self) {
        self.copies.clear();
        self.sums.clear();
    }

    /// The variable or constant that this was copied from.
    pub fn first(&self, key: FactKey) -> FactKey {
        self.copies.get(&key).copied().unwrap_or(key)
    }

    pub fn sum(&self, key: FactKey) -> Sum {
        if let Some(it) = self.sums.get(&key) {
            return it.clone();
        }
        let key = self.first(key);
        if let Some(number) = key.number() {
            return number;
        }
        match self.sums.get(&key).or(self.fixed.get(&key)) {
            Some(it) => it.clone(),
            None => Sum {
                terms: vec![(key, 1)],
                ..Sum::default()
            },
        }
    }

    /// The result of an operator whose result Rattle proved to be exact.
    pub fn apply(&self, op: Binary, a: FactKey, b: FactKey) -> Option<Sum> {
        let (a, b) = (self.sum(a), self.sum(b));
        match op {
            Binary::Add(Mode::Strict) => a.plus(b, 1),
            Binary::Sub(Mode::Strict) => a.plus(b, -1),
            Binary::Mul(Mode::Strict) => {
                let of = a.of.or(b.of);
                let product = if b.is_number() {
                    a.times(b.more)
                } else if a.is_number() {
                    b.times(a.more)
                } else {
                    None
                };
                product.map(|it| Sum { of, ..it })
            }
            _ => None,
        }
    }

    /// Notes that variables now have these values.
    pub fn sets(&mut self, keys: &[FactKey], values: &[FactKey], sum: Option<Sum>) {
        let copies: Vec<_> = values.iter().map(|&it| self.first(it)).collect();
        for key in keys {
            self.copies.retain(|own, from| own != key && from != key);
            self.sums
                .retain(|own, sum| own != key && !sum.mentions(*key));
        }
        for (&key, from) in keys.iter().zip(copies) {
            // Keep a copied negative displacement in its local. Folding it into the constant
            // part can make a valid dynamic offset fail the static alignment check.
            if !matches!(
                from,
                FactKey::Unknown | FactKey::Address | FactKey::Constant(..0)
            ) && !keys.contains(&from)
            {
                self.copies.insert(key, from);
            }
        }
        if let ([key], Some(sum)) = (keys, sum)
            && !sum.mentions(*key)
        {
            self.sums.insert(*key, sum);
        }
    }
}
