//! The address calculations for a place. Adjacent field projections add one constant on each ABI.
//! The type they start from matters only where an index steps by whole values.

use super::{LoweredUnit, Scope};
use rattle_ir::layout::Abi;
use rattle_ir::syntax::{Operand, Place, Projection};
use rattle_ir::types::{Id, Result, Type};

pub struct Address<'p> {
    pub ty: Id,
    pub unaligned: bool,
    pub steps: Vec<Step<'p>>,
}

pub enum Step<'p> {
    Bytes([u64; 3]),
    Index(Id, &'p Operand),
}

impl LoweredUnit<'_> {
    pub fn address<'p>(&self, scope: &Scope, place: &'p Place) -> Result<Address<'p>> {
        let types = &self.program.types;
        let mut ty = types.resolve(place.ty, &scope.environment)?;
        let mut steps = Vec::new();
        let mut unaligned = false;
        let mut offset = [0u64; 3];
        let flush = |steps: &mut Vec<_>, offset: &mut [u64; 3]| {
            if *offset != [0; 3] {
                steps.push(Step::Bytes(std::mem::take(offset)));
            }
        };
        for part in &place.projections {
            match part {
                Projection::Unaligned => unaligned = true,
                Projection::Field(variant, index) => {
                    let missing = || format!("a place has no field {variant}.{index}");
                    ty = match *types.get(ty) {
                        Type::Array(element, len) | Type::Simd(element, len)
                            if *variant == 0 && (*index as u64) < len =>
                        {
                            for abi in Abi::ALL {
                                offset[abi as usize] +=
                                    self.layouts.get(element, abi)?.size * *index as u64;
                            }
                            element
                        }
                        Type::Named(..) => {
                            let field = types
                                .variants(ty)?
                                .get(*variant)
                                .and_then(|it| it.get(*index))
                                .ok_or_else(missing)?;
                            for abi in Abi::ALL {
                                offset[abi as usize] +=
                                    self.layouts.get(ty, abi)?.offsets[*variant][*index];
                            }
                            *field
                        }
                        _ => return Err(missing()),
                    };
                }
                Projection::Further(count) | Projection::Element(count) => {
                    flush(&mut steps, &mut offset);
                    if matches!(part, Projection::Element(_)) {
                        let (Type::Array(element, _) | Type::Simd(element, _)) = *types.get(ty)
                        else {
                            return Err(format!("{} isn't an array", types.name(ty)));
                        };
                        ty = element;
                    }
                    steps.push(Step::Index(ty, count));
                }
            }
        }
        flush(&mut steps, &mut offset);
        Ok(Address {
            ty,
            unaligned,
            steps,
        })
    }
}
