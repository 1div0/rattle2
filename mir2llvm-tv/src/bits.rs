//! Bit-vector semantics shared by the MIR operators and the individual hardware instructions.

use crate::term::{Op, T, Terms};

impl Terms {
    pub(crate) fn move_bits(&mut self, source: T, mask: T, deposit: bool) -> T {
        let width = self.width(source);
        let one = self.constant(1, width);
        let mut rank = self.constant(0, width);
        let mut result = rank;
        for i in 0..width {
            let place = self.constant(i.into(), width);
            let selected = self.binary(Op::LShr, mask, place);
            let selected = self.and(selected, one);
            let (from, to) = if deposit {
                (rank, place)
            } else {
                (place, rank)
            };
            let bit = self.binary(Op::LShr, source, from);
            let bit = self.and(bit, selected);
            let moved = self.binary(Op::Shl, bit, to);
            result = self.or(result, moved);
            rank = self.add(rank, selected);
        }
        result
    }

    /// Keep each half separate so a 128-bit product needs no 256-bit term.
    pub(crate) fn carryless(&mut self, a: T, b: T) -> [T; 2] {
        let width = self.width(a);
        let zero = self.constant(0, width);
        let (mut low, mut high) = (zero, zero);
        for i in 0..width {
            let bit = self.extract(b, i, 1);
            let term = self.pick(bit, a, zero);
            let left = self.constant(i.into(), width);
            let part = self.binary(Op::Shl, term, left);
            low = self.binary(Op::Xor, low, part);
            if i != 0 {
                let right = self.constant((width - i).into(), width);
                let part = self.binary(Op::LShr, term, right);
                high = self.binary(Op::Xor, high, part);
            }
        }
        [low, high]
    }

    fn sigma(&mut self, value: T, a: u32, b: u32, c: u32, shift: bool) -> T {
        let [a, b, c] = [a, b, c].map(|n| self.constant(n.into(), 32));
        let x = self.funnel(false, value, value, a);
        let y = self.funnel(false, value, value, b);
        let z = if shift {
            self.binary(Op::LShr, value, c)
        } else {
            self.funnel(false, value, value, c)
        };
        let xy = self.binary(Op::Xor, x, y);
        self.binary(Op::Xor, xy, z)
    }

    pub(crate) fn sha_round(&mut self, [a, b, c, d, e, f, g, h]: [T; 8], sum: T) -> [T; 8] {
        let s0 = self.sigma(a, 2, 13, 22, false);
        let s1 = self.sigma(e, 6, 11, 25, false);
        let ef = self.and(e, f);
        let ne = self.not(e);
        let neg = self.and(ne, g);
        let choice = self.binary(Op::Xor, ef, neg);
        let ab = self.and(a, b);
        let ac = self.and(a, c);
        let bc = self.and(b, c);
        let both = self.binary(Op::Xor, ab, ac);
        let majority = self.binary(Op::Xor, both, bc);
        let t1 = self.add(h, s1);
        let t1 = self.add(t1, choice);
        let t1 = self.add(t1, sum);
        let t2 = self.add(s0, majority);
        [self.add(t1, t2), a, b, c, self.add(d, t1), e, f, g]
    }

    pub(crate) fn schedule_start(&mut self, w16: T, w15: T) -> T {
        let s0 = self.sigma(w15, 7, 18, 3, true);
        self.add(w16, s0)
    }

    pub(crate) fn schedule_end(&mut self, partial: T, w2: T) -> T {
        let s1 = self.sigma(w2, 17, 19, 10, true);
        self.add(partial, s1)
    }

    pub(crate) fn finish_schedule(&mut self, partial: [T; 4], last: [T; 4]) -> [T; 4] {
        let first = self.schedule_end(partial[0], last[2]);
        let second = self.schedule_end(partial[1], last[3]);
        [
            first,
            second,
            self.schedule_end(partial[2], first),
            self.schedule_end(partial[3], second),
        ]
    }
}
