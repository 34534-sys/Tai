// Values whose type is only known when the code runs: what `json_decode` or a query gives, or
// what is in arrays and Dicts that hold different things. Most of them are numbers, short
// texts, arrays, and Dicts with a few names. The work for these is written out here, and
// everything else goes to the functions that the interpreter uses.
use super::*;
use std::mem::offset_of;
use support::{NAME, NAMED, Site};

/// One side of an operator.
enum Side {
    Int(V),
    Real(V),
    Bool(V),
    Text(Spot),
    Any(Spot),
    Other(Spot),
}
/// A part of a value: where it is, and whether it is inside of that value and no copy.
pub(super) struct Part {
    pub(super) at: V,
    pub(super) there: V,
}
// A comparison gives the kind of a number.
const _: () = assert!(tag::INT == 0 && tag::REAL == 1);

/// The type of what is in an array or Dict of this type.
pub(super) fn inner(ty: &Ty) -> &Ty {
    match ty {
        Ty::List(t) | Ty::Dict(t) => t,
        _ => &Ty::Any,
    }
}
/// The text of a constant.
pub(super) fn text(x: &Node) -> Option<&Str> {
    match &x.kind {
        Kind::Const(Value::String(s)) => Some(s),
        _ => None,
    }
}

// Operators.
impl<'e> Emit<'e, '_, '_> {
    /// Texts of the program with more bytes are not part of the code.
    const WRITTEN_OUT: usize = 32;
    fn side(&mut self, x: &'e Node) -> Side {
        match (self.eval(x, None), &x.ty) {
            (Got::Number(v), Ty::Int) => Side::Int(v),
            (Got::Number(v), Ty::Real) => Side::Real(v),
            (Got::Number(v), Ty::Bool) => Side::Bool(v),
            (got, ty) => {
                let s = self.settle(got, ty);
                match ty {
                    Ty::Text => Side::Text(s),
                    Ty::Any => Side::Any(s),
                    _ => Side::Other(s),
                }
            }
        }
    }
    /// The address of the value, for a function outside.
    fn side_at(&mut self, x: &Side) -> V {
        let (v, ty) = match x {
            Side::Int(v) => (*v, Ty::Int),
            Side::Real(v) => (*v, Ty::Real),
            Side::Bool(v) => (*v, Ty::Bool),
            Side::Text(s) | Side::Any(s) | Side::Other(s) => return self.address(*s),
        };
        let c = Spot::Cell(self.cell());
        self.write_number(Some(v), &ty, c);
        self.address(c)
    }
    /// Goes to `ints` with two Ints, to `reals` with two numbers of which at least one is a
    /// Float, and to `other` with anything else or if there is no such block. Says whether
    /// it may go to the first two.
    fn split(
        &mut self,
        sides: &[Side; 2],
        ints: Option<Block>,
        reals: Option<Block>,
        other: Block,
    ) -> [bool; 2] {
        // Together the kinds of two Ints are zero, and those of two numbers at most one.
        let mut kinds = None;
        let mut real = false;
        for s in sides {
            let kind = match s {
                Side::Int(_) => continue,
                Side::Real(_) => {
                    real = true;
                    continue;
                }
                Side::Any(s) => self.tag(*s),
                _ => {
                    self.go(other);
                    return [false; 2];
                }
            };
            kinds = Some(match kinds {
                Some(more) => self.b.ins().bor(more, kind),
                None => kind,
            })
        }
        let ints = ints.filter(|_| !real);
        let used = [ints.is_some(), reals.is_some()];
        let kinds = kinds.expect("the type of one side is not known");
        if let Some(ints) = ints {
            let same = self.b.ins().icmp_imm_u(IntCC::Equal, kinds, tag::INT);
            let next = if reals.is_some() { self.block() } else { other };
            self.b.ins().brif(same, ints, &[], next, &[]);
            if reals.is_none() {
                return used;
            }
            self.enter(next)
        }
        match reals {
            Some(reals) => {
                let test = if real {
                    IntCC::UnsignedLessThanOrEqual
                } else {
                    IntCC::Equal
                };
                let good = self.b.ins().icmp_imm_u(test, kinds, tag::REAL);
                self.b.ins().brif(good, reals, &[], other, &[]);
            }
            None => self.go(other),
        }
        used
    }
    /// Both sides as Ints, which they are.
    fn ints(&mut self, sides: &[Side; 2]) -> [V; 2] {
        [0, 1].map(|i| match &sides[i] {
            Side::Int(v) => *v,
            Side::Any(s) => self.word(*s),
            _ => unreachable!("not a number"),
        })
    }
    /// Both sides as Floats. One of them is a Float already.
    fn reals(&mut self, sides: &[Side; 2]) -> [V; 2] {
        [0, 1].map(|i| match &sides[i] {
            Side::Int(v) => self.b.ins().fcvt_from_sint(F64, *v),
            Side::Real(v) => *v,
            Side::Any(s) => {
                let real = self.load(F64, *s, 8);
                if let Side::Int(_) = sides[1 - i] {
                    return real;
                }
                let int = self.word(*s);
                let int = self.b.ins().fcvt_from_sint(F64, int);
                let kind = self.tag(*s);
                self.b.ins().select(kind, real, int)
            }
            _ => unreachable!("not a number"),
        })
    }
    /// Two Ints. Goes to `other` when there is no answer.
    fn any_ints(&mut self, op: Op, sides: &[Side; 2], right: &'e Node, other: Block) -> V {
        let constant = match right.kind {
            Kind::Const(Value::Int(c)) => Some(c),
            _ => None,
        };
        let [x, y] = self.ints(sides);
        let next = self.block();
        match op {
            Op::Add | Op::Sub | Op::Mul => {
                let (v, over) = checked(&mut self.b, op, x, y, constant);
                self.b.ins().brif(over, other, &[], next, &[]);
                self.enter(next);
                v
            }
            Op::Div | Op::Rem => {
                if constant.is_none_or(|c| c == 0 || c == -1) {
                    // Zero, or -1, with which the least number has no answer.
                    let more = self.b.ins().iadd_imm_s(y, 1);
                    let odd = self.b.ins().icmp_imm_u(IntCC::UnsignedLessThan, more, 2);
                    self.b.ins().brif(odd, other, &[], next, &[]);
                    self.enter(next)
                }
                match op {
                    Op::Div => self.b.ins().sdiv(x, y),
                    _ => self.b.ins().srem(x, y),
                }
            }
        }
    }
    /// The same for two numbers of which one is a Float.
    fn any_reals(&mut self, op: Op, sides: &[Side; 2], other: Block) -> V {
        let [x, y] = self.reals(sides);
        match op {
            Op::Add => self.b.ins().fadd(x, y),
            Op::Sub => self.b.ins().fsub(x, y),
            Op::Mul => self.b.ins().fmul(x, y),
            Op::Div => {
                let zero = self.b.ins().f64const(0.);
                let zero = self.b.ins().fcmp(FloatCC::Equal, y, zero);
                let next = self.block();
                self.b.ins().brif(zero, other, &[], next, &[]);
                self.enter(next);
                self.b.ins().fdiv(x, y)
            }
            Op::Rem => unreachable!("it always goes outside"),
        }
    }
    /// Does it as the interpreter does.
    fn calc_outside(&mut self, op: Op, sides: &[Side; 2], out: Spot) {
        let op = support::OPS.iter().position(|o| *o == op).unwrap_or(0);
        let args = [
            self.ctx(),
            self.int(op as i64),
            self.side_at(&sides[0]),
            self.side_at(&sides[1]),
            self.address(out),
            self.int(self.line as i64),
        ];
        let ok = self.ask(support::calc as *const (), &args);
        self.must(ok)
    }
    /// An operator for two values of any type.
    pub(super) fn any_calc(&mut self, op: Op, p: &'e [Node; 2], to: Option<Spot>) -> Got {
        let sides = [self.side(&p[0]), self.side(&p[1])];
        let place = self.result(to);
        let (ints, reals) = (self.block(), self.block());
        let (slow, done) = (self.cold(), self.block());
        let real = (op != Op::Rem).then_some(reals);
        let used = self.split(&sides, Some(ints), real, slow);
        if used[0] {
            self.enter(ints);
            let x = self.any_ints(op, &sides, &p[1], slow);
            self.write_number(Some(x), &Ty::Int, place.0);
            self.go(done)
        }
        if used[1] {
            self.enter(reals);
            let x = self.any_reals(op, &sides, slow);
            self.write_number(Some(x), &Ty::Real, place.0);
            self.go(done)
        }
        self.enter(slow);
        self.calc_outside(op, &sides, place.0);
        self.go(done);
        self.enter(done);
        self.got(place, &Ty::Any)
    }
    /// The same when the program only goes on with an Int, or with a Float.
    pub(super) fn number_calc(&mut self, op: Op, p: &'e [Node; 2], t: &Rc<str>, ty: &Ty) -> V {
        let sides = [self.side(&p[0]), self.side(&p[1])];
        let (good, slow, done) = (self.block(), self.cold(), self.block());
        let r = register(ty).expect("a number");
        let answer = self.b.append_block_param(done, r);
        let int = *ty == Ty::Int;
        let real = !int && op != Op::Rem;
        let used = self.split(&sides, int.then_some(good), real.then_some(good), slow);
        if used != [false; 2] {
            self.enter(good);
            let x = match int {
                true => self.any_ints(op, &sides, &p[1], slow),
                false => self.any_reals(op, &sides, slow),
            };
            self.b.ins().jump(done, &[x.into()]);
        }
        self.enter(slow);
        let c = self.cell();
        self.calc_outside(op, &sides, Spot::Cell(c));
        // It may be anything, which ends here if it is no number.
        self.own(c, &Ty::Any);
        self.check(Spot::Cell(c), t);
        self.disown(c);
        let x = self.load(r, Spot::Cell(c), 8);
        self.b.ins().jump(done, &[x.into()]);
        self.enter(done);
        answer
    }
    /// A comparison of two values of any type.
    pub(super) fn any_test(&mut self, test: Test, p: &'e [Node; 2]) -> V {
        let sides = [self.side(&p[0]), self.side(&p[1])];
        let known = p.iter().find_map(text);
        let done = self.block();
        let answer = self.b.append_block_param(done, I8);
        let equal = matches!(test, Test::Equal | Test::NotEqual);
        let not = test == Test::NotEqual;
        let alike = match &sides {
            [Side::Any(x), own] | [own, Side::Any(x)] if equal => match own {
                Side::Text(_) => Some((*x, own, tag::TEXT)),
                Side::Bool(_) => Some((*x, own, tag::BOOL)),
                _ => None,
            },
            _ => None,
        };
        if let Some((x, own, kind)) = alike {
            // Values of two kinds are never the same.
            let first = self.tag(x);
            let alike = self.b.ins().icmp_imm_u(IntCC::Equal, first, kind);
            let next = self.block();
            let other = self.b.ins().iconst(I8, i64::from(not));
            self.b.ins().brif(alike, next, &[], done, &[other.into()]);
            self.enter(next);
            let same = match own {
                Side::Bool(y) => {
                    let x = self.load(I8, x, 8);
                    self.b.ins().icmp(IntCC::Equal, x, *y)
                }
                Side::Text(y) => self.same_text(x, *y, known),
                _ => unreachable!("another kind"),
            };
            let same = self.if_not(same, not);
            self.b.ins().jump(done, &[same.into()]);
            self.enter(done);
            return answer;
        }
        let (ints, reals) = (self.block(), self.block());
        let (other, slow) = (self.block(), self.cold());
        let used = self.split(&sides, Some(ints), Some(reals), other);
        if used[0] {
            self.enter(ints);
            let [x, y] = self.ints(&sides);
            let x = self.compare(&Ty::Int, test, x, y);
            self.b.ins().jump(done, &[x.into()]);
        }
        if used[1] {
            self.enter(reals);
            let [x, y] = self.reals(&sides);
            let x = self.compare(&Ty::Real, test, x, y);
            self.b.ins().jump(done, &[x.into()]);
        }
        self.enter(other);
        if equal && let [Side::Any(a), Side::Any(b)] = &sides {
            let kinds = [self.tag(*a), self.tag(*b)];
            let all = kinds.map(|k| self.b.ins().icmp_imm_u(IntCC::Equal, k, tag::TEXT));
            let texts = self.b.ins().band(all[0], all[1]);
            let next = self.block();
            self.b.ins().brif(texts, next, &[], slow, &[]);
            self.enter(next);
            let same = self.same_text(*a, *b, None);
            let same = self.if_not(same, not);
            self.b.ins().jump(done, &[same.into()]);
        } else {
            self.go(slow)
        }
        self.enter(slow);
        let which = support::TESTS.iter().position(|t| *t == test).unwrap_or(0);
        let args = [
            self.ctx(),
            self.int(which as i64),
            self.side_at(&sides[0]),
            self.side_at(&sides[1]),
            self.int(self.line as i64),
        ];
        let x = self.ask(support::test as *const (), &args);
        self.must(x);
        let x = self.b.ins().icmp_imm_u(IntCC::Equal, x, 2);
        self.b.ins().jump(done, &[x.into()]);
        self.enter(done);
        answer
    }
    /// The Bool, or the other one.
    pub(super) fn if_not(&mut self, x: V, not: bool) -> V {
        if not {
            self.b.ins().bxor_imm_u(x, 1)
        } else {
            x
        }
    }
    /// Whether two texts are the same. The second one may be known now.
    pub(super) fn same_text(&mut self, a: Spot, b: Spot, known: Option<&Str>) -> V {
        let done = self.block();
        let answer = self.b.append_block_param(done, I8);
        let [yes, no] = [1, 0].map(|x| self.b.ins().iconst(I8, x));
        let len = offset_of!(Head, len) as i32;
        let (p, q) = (self.word(a), self.word(b));
        let next = self.block();
        let bytes = known.map(|s| s.as_bytes());
        if let Some(bytes) = bytes.filter(|s| s.len() <= Self::WRITTEN_OUT) {
            let count = self.b.ins().load(I64, FLAGS, p, len);
            let alike = bytes.len() as i64;
            let alike = self.b.ins().icmp_imm_u(IntCC::Equal, count, alike);
            self.b.ins().brif(alike, next, &[], done, &[no.into()]);
            self.enter(next);
            let same = self.has_bytes(p, Str::HEAD, bytes);
            self.b.ins().jump(done, &[same.into()]);
        } else {
            let one = self.b.ins().icmp(IntCC::Equal, p, q);
            self.b.ins().brif(one, done, &[yes.into()], next, &[]);
            self.enter(next);
            let counts = [p, q].map(|p| self.b.ins().load(I64, FLAGS, p, len));
            let alike = self.b.ins().icmp(IntCC::Equal, counts[0], counts[1]);
            let more = self.block();
            self.b.ins().brif(alike, more, &[], done, &[no.into()]);
            self.enter(more);
            let args = [a, b].map(|s| self.address(s));
            let same = self.ask(support::same as *const (), &args);
            let same = self.b.ins().ireduce(I8, same);
            self.b.ins().jump(done, &[same.into()]);
        }
        self.enter(done);
        answer
    }
}

// Parts of values.
impl<'e> Emit<'e, '_, '_> {
    fn site(&mut self, name: &str, as_field: bool) -> V {
        let site = Site::new(name, self.line, as_field);
        let site = self.shared.kept.keep(site);
        self.int(site)
    }
    /// The value of a name in the block of a Dict, if it is where this site found it the last
    /// time. Else goes to `other`.
    fn name_in(&mut self, dict: V, site: V, name: &str, other: Block) -> V {
        if name.len() > Self::WRITTEN_OUT {
            self.go(other);
            let nowhere = self.block();
            self.enter(nowhere);
            return self.int(0);
        }
        let at = self.shared.layout;
        let many = self.b.ins().uload8(I64, FLAGS, dict, at.many);
        let count = self.b.ins().load(I64, FLAGS, dict, at.count);
        let last = offset_of!(Site, at) as i32;
        let last = self.b.ins().load(I64, FLAGS, site, last);
        let few = self.b.ins().icmp_imm_u(IntCC::Equal, many, 0);
        let inside = self.b.ins().icmp(IntCC::UnsignedLessThan, last, count);
        let good = self.b.ins().band(few, inside);
        let (next, more, found) = (self.block(), self.block(), self.block());
        self.b.ins().brif(good, next, &[], other, &[]);
        self.enter(next);
        let names = self.b.ins().load(I64, FLAGS, dict, at.names);
        let far = self.b.ins().imul_imm_s(last, size_of::<Named>() as i64);
        let item = self.b.ins().iadd(names, far);
        let len = self.b.ins().load(I64, FLAGS, item, NAME as i32 + 8);
        let alike = self
            .b
            .ins()
            .icmp_imm_u(IntCC::Equal, len, name.len() as i64);
        self.b.ins().brif(alike, more, &[], other, &[]);
        self.enter(more);
        let block = self.b.ins().load(I64, FLAGS, item, NAME as i32);
        let same = self.has_bytes(block, support::COUNTS, name.as_bytes());
        self.b.ins().brif(same, found, &[], other, &[]);
        self.enter(found);
        self.b.ins().iadd_imm_s(item, NAMED as i64)
    }
    /// Whether these bytes are at this place in a block. There must be room for whole words.
    fn has_bytes(&mut self, block: V, from: usize, bytes: &[u8]) -> V {
        let mut other = None;
        for (i, part) in bytes.chunks(8).enumerate() {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            let word = self.int(i64::from_le_bytes(word));
            let x = self.b.ins().load(I64, FLAGS, block, (from + 8 * i) as i32);
            let mut x = self.b.ins().bxor(x, word);
            if part.len() < 8 {
                // The bytes after the last one mean nothing.
                x = self.b.ins().ishl_imm_u(x, 64 - 8 * part.len() as i64)
            }
            other = Some(match other {
                Some(more) => self.b.ins().bor(more, x),
                None => x,
            })
        }
        match other {
            Some(x) => self.b.ins().icmp_imm_u(IntCC::Equal, x, 0),
            None => self.b.ins().iconst(I8, 1),
        }
    }
    /// The value of a constant name in a Dict.
    pub(super) fn known_name(&mut self, dict: Spot, name: &str, as_field: bool) -> Spot {
        let site = self.site(name, as_field);
        let (slow, done) = (self.cold(), self.block());
        let at = self.b.append_block_param(done, I64);
        let p = self.word(dict);
        let x = self.name_in(p, site, name, slow);
        self.b.ins().jump(done, &[x.into()]);
        self.enter(slow);
        let args = [self.ctx(), self.address(dict), site];
        let x = self.ask(support::find as *const (), &args);
        self.must(x);
        self.b.ins().jump(done, &[x.into()]);
        self.enter(done);
        Spot::At(at, 0)
    }
    /// Whether a name is in a Dict.
    pub(super) fn any_has(&mut self, p: &'e [Node; 2]) -> V {
        let args = [self.value(&p[0]), self.value(&p[1])];
        let (slow, done) = (self.block(), self.block());
        let answer = self.b.append_block_param(done, I8);
        let any = p.iter().any(|x| x.ty == Ty::Any);
        let mut site = None;
        if let Some(name) = text(&p[1]) {
            let at = self.site(name, false);
            if any {
                let first = self.tag(args[0]);
                let dict = self.b.ins().icmp_imm_u(IntCC::Equal, first, tag::DICT);
                let next = self.block();
                self.b.ins().brif(dict, next, &[], slow, &[]);
                self.enter(next)
            } else {
                site = Some(at)
            }
            let p = self.word(args[0]);
            self.name_in(p, at, name, slow);
            let yes = self.b.ins().iconst(I8, 1);
            self.b.ins().jump(done, &[yes.into()]);
        } else {
            self.go(slow)
        }
        self.enter(slow);
        let [a, key] = args.map(|s| self.address(s));
        let x = if any {
            let line = self.int(self.line as i64);
            let ctx = self.ctx();
            let x = self.ask(support::any_has as *const (), &[ctx, a, key, line]);
            self.must(x);
            self.b.ins().icmp_imm_u(IntCC::Equal, x, 2)
        } else {
            let x = match site {
                Some(site) => self.ask(support::known as *const (), &[a, site]),
                None => self.ask(support::has as *const (), &[a, key]),
            };
            self.b.ins().ireduce(I8, x)
        };
        self.b.ins().jump(done, &[x.into()]);
        self.enter(done);
        answer
    }
    /// How many characters, elements or names there are.
    pub(super) fn length(&mut self, x: &'e Node) -> V {
        let s = self.seen(x);
        let at = self.shared.layout;
        if let Ty::List(_) = x.ty {
            let p = self.word(s);
            return self.b.ins().load(I64, FLAGS, p, at.len);
        }
        let (slow, done) = (self.block(), self.block());
        let answer = self.b.append_block_param(done, I64);
        let quick = match x.ty {
            Ty::Text => {
                let p = self.word(s);
                let count = offset_of!(Head, count) as i32;
                let count = self.b.ins().load(I64, FLAGS, p, count);
                let known = self.b.ins().band_imm_u(count, 1);
                Some((known, self.b.ins().ushr_imm_u(count, 1)))
            }
            Ty::Dict(_) => {
                let p = self.word(s);
                let many = self.b.ins().uload8(I64, FLAGS, p, at.many);
                let few = self.b.ins().icmp_imm_u(IntCC::Equal, many, 0);
                Some((few, self.b.ins().load(I64, FLAGS, p, at.count)))
            }
            _ => None,
        };
        if let Some((known, count)) = quick {
            self.b.ins().brif(known, done, &[count.into()], slow, &[]);
            self.enter(slow);
            let p = self.address(s);
            let count = self.ask(support::length as *const (), &[p]);
            self.b.ins().jump(done, &[count.into()]);
            self.enter(done);
            return answer;
        }
        let first = self.tag(s);
        let list = self.b.ins().icmp_imm_u(IntCC::Equal, first, tag::LIST);
        let fast = self.block();
        self.b.ins().brif(list, fast, &[], slow, &[]);
        self.enter(fast);
        let p = self.word(s);
        let len = self.b.ins().load(I64, FLAGS, p, at.len);
        self.b.ins().jump(done, &[len.into()]);
        self.enter(slow);
        let args = [self.ctx(), self.address(s), self.int(self.line as i64)];
        let more = self.ask(support::any_length as *const (), &args);
        self.must(more);
        let len = self.b.ins().iadd_imm_s(more, -1);
        self.b.ins().jump(done, &[len.into()]);
        self.enter(done);
        answer
    }
    /// Goes to `done` with an element of any type. The array itself has it there, or it is a
    /// number that goes to a cell. If it is stored in another way, or `inside` is zero, goes
    /// to `other`.
    fn loose_in(&mut self, [how, data, i]: [V; 3], inside: Option<V>, done: Block, other: Block) {
        if let Some(inside) = inside {
            let next = self.block();
            self.b.ins().brif(inside, next, &[], other, &[]);
            self.enter(next)
        }
        let (mixed, numbers, copy) = (self.block(), self.block(), self.block());
        let plain = self.b.ins().icmp_imm_u(IntCC::Equal, how, stored::MIXED);
        self.b.ins().brif(plain, mixed, &[], numbers, &[]);
        self.enter(mixed);
        let at = self.place(data, i, &Ty::Any);
        self.found(done, at, true);
        self.enter(numbers);
        let real = self.b.ins().icmp_imm_u(IntCC::Equal, how, stored::REAL);
        let int = self.b.ins().icmp_imm_u(IntCC::Equal, how, stored::INT);
        let good = self.b.ins().bor(real, int);
        self.b.ins().brif(good, copy, &[], other, &[]);
        self.enter(copy);
        let kind = self.b.ins().uextend(I64, real);
        let from = self.place(data, i, &Ty::Int);
        let word = self.b.ins().load(I64, FLAGS, from, 0);
        let c = Spot::Cell(self.cell());
        self.write([kind, word], c);
        let at = self.address(c);
        self.found(done, at, false)
    }
    fn found(&mut self, done: Block, at: V, there: bool) {
        let there = self.b.ins().iconst(I8, i64::from(there));
        self.b.ins().jump(done, &[at.into(), there.into()]);
    }
    /// The block where a part is found.
    fn part(&mut self) -> (Block, Part) {
        let done = self.block();
        let at = self.b.append_block_param(done, I64);
        let there = self.b.append_block_param(done, I8);
        (done, Part { at, there })
    }
    /// An element of any type. `inside` is None when it is in the array for sure.
    pub(super) fn loose_element(&mut self, of: [V; 3], inside: Option<V>, list: Spot) -> Part {
        let slow = self.cold();
        let (done, part) = self.part();
        self.loose_in(of, inside, done, slow);
        self.enter(slow);
        // Nobody has to end what comes out.
        let out = Spot::Cell(self.cell());
        let out = self.address(out);
        let line = self.int(self.line as i64);
        let args = [self.ctx(), self.address(list), of[2], out, line];
        let ok = self.ask(support::element as *const (), &args);
        self.must(ok);
        self.found(done, out, false);
        self.enter(done);
        part
    }
    /// Part of a value of any type. A new value, like a column of a table, stays in a cell
    /// until the end of the statement.
    pub(super) fn any_part(&mut self, a: Spot, ty: &Ty, key: &'e Node, as_field: bool) -> Part {
        let slow = self.block();
        let (done, part) = self.part();
        let own = self.cell();
        self.write_number(None, &Ty::Unit, Spot::Cell(own));
        self.own(own, &Ty::Any);
        let out = self.address(Spot::Cell(own));
        let first = match kind(ty) {
            Some(kind) => self.int(kind),
            None => self.tag(a),
        };
        let x = if let Some(name) = text(key) {
            let site = self.site(name, as_field);
            let dict = self.b.ins().icmp_imm_u(IntCC::Equal, first, tag::DICT);
            let next = self.block();
            self.b.ins().brif(dict, next, &[], slow, &[]);
            self.enter(next);
            let p = self.word(a);
            let x = self.name_in(p, site, name, slow);
            self.found(done, x, true);
            self.enter(slow);
            let args = [self.ctx(), self.address(a), site, out];
            self.ask(support::field as *const (), &args)
        } else {
            let (i, whole, key) = match self.eval(key, None) {
                Got::Number(i) if key.ty == Ty::Int => (Some(i), None, Err((i, Ty::Int))),
                got => {
                    let s = self.settle(got, &key.ty);
                    let any = key.ty == Ty::Any;
                    let whole = any.then(|| {
                        let kind = self.tag(s);
                        self.b.ins().icmp_imm_u(IntCC::Equal, kind, tag::INT)
                    });
                    (any.then(|| self.word(s)), whole, Ok(s))
                }
            };
            if let Some(i) = i {
                let mut list = self.b.ins().icmp_imm_u(IntCC::Equal, first, tag::LIST);
                if let Some(whole) = whole {
                    list = self.b.ins().band(list, whole)
                }
                let next = self.block();
                self.b.ins().brif(list, next, &[], slow, &[]);
                self.enter(next);
                let p = self.word(a);
                let at = self.shared.layout;
                let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
                let len = self.b.ins().load(I64, FLAGS, p, at.len);
                let data = self.b.ins().load(I64, FLAGS, p, at.data);
                let inside = self.b.ins().icmp(IntCC::UnsignedLessThan, i, len);
                self.loose_in([how, data, i], Some(inside), done, slow)
            } else {
                self.go(slow)
            }
            self.enter(slow);
            let key = match key {
                Ok(s) => s,
                Err((i, ty)) => {
                    let c = Spot::Cell(self.cell());
                    self.write_number(Some(i), &ty, c);
                    c
                }
            };
            let line = self.int(self.line as i64);
            let args = [self.ctx(), self.address(a), self.address(key), out, line];
            self.ask(support::index as *const (), &args)
        };
        self.must(x);
        let there = self.b.ins().icmp(IntCC::NotEqual, x, out);
        self.b.ins().jump(done, &[x.into(), there.into()]);
        self.enter(done);
        part
    }
}

// Changes.
impl<'e> Emit<'e, '_, '_> {
    /// Fails if a value of any type is not of this kind.
    pub(super) fn must_be(&mut self, s: Spot, ty: &Ty, kind: i64, what: i64) {
        if *ty == Ty::Any {
            let first = self.tag(s);
            let other = self.b.ins().icmp_imm_u(IntCC::NotEqual, first, kind);
            self.fault_if(other, what)
        }
    }
    /// `push`. Asks for the place of the array when the value is there. `ty` is the type that the
    /// array has afterwards, and `var` the variable that has it.
    pub(super) fn push_to(
        &mut self,
        old: &Ty,
        x: &'e Node,
        ty: &Ty,
        var: Option<usize>,
        place: impl FnOnce(&mut Self) -> Spot,
    ) {
        if *old != Ty::Any {
            let words = self.taken(x);
            let to = place(self);
            return self.push(to, inner(ty), words, var);
        }
        // The value must end if this fails.
        let c = self.row([x].into_iter());
        let to = place(self);
        self.must_be(to, old, tag::LIST, fault::PUSH);
        self.give(c, [x].into_iter());
        let words = self.words(Spot::Cell(c), &x.ty);
        self.push(to, inner(ty), words, var)
    }
    /// The same for `set_at`.
    pub(super) fn set_in(
        &mut self,
        old: &Ty,
        [i, x]: [&'e Node; 2],
        ty: &Ty,
        var: Option<usize>,
        place: impl FnOnce(&mut Self) -> Spot,
    ) {
        if *old != Ty::Any && i.ty == Ty::Int {
            let i = self.number(i);
            let words = self.taken(x);
            let to = place(self);
            return self.set_at(to, inner(ty), i, (words, &x.ty), var);
        }
        let at = self.value(i);
        let c = self.row([x].into_iter());
        let to = place(self);
        self.must_be(to, old, tag::LIST, fault::SET_AT);
        self.must_be(at, &i.ty, tag::INT, fault::SET_AT);
        self.give(c, [x].into_iter());
        let (i, words) = (self.word(at), self.words(Spot::Cell(c), &x.ty));
        self.set_at(to, inner(ty), i, (words, &x.ty), var)
    }
    /// The same for `put`.
    pub(super) fn put_in(
        &mut self,
        old: &Ty,
        [key, x]: [&'e Node; 2],
        place: impl FnOnce(&mut Self) -> Spot,
    ) {
        let name = text(key);
        let at = name.is_none().then(|| self.value(key));
        let c = self.row([x].into_iter());
        let to = place(self);
        self.must_be(to, old, tag::DICT, fault::PUT);
        if let Some(at) = at {
            self.must_be(at, &key.ty, tag::TEXT, fault::PUT)
        }
        self.give(c, [x].into_iter());
        if let Some(name) = name {
            return self.put_known(to, inner(old), name, c, &x.ty);
        }
        let all = at.into_iter().chain([Spot::Cell(c)]);
        let args: Vec<_> = [to]
            .into_iter()
            .chain(all)
            .map(|s| self.address(s))
            .collect();
        self.outside(support::put as *const (), &args, None);
    }
    /// Gives a constant name a value of its own, which is in a cell. `elem` is the type of all
    /// values in the Dict before.
    fn put_known(&mut self, to: Spot, elem: &Ty, name: &str, x: usize, ty: &Ty) {
        let site = self.site(name, false);
        let p = self.word(to);
        let owners = self.b.ins().load(I64, FLAGS, p, 0);
        let alone = self.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
        let (next, slow, done) = (self.block(), self.cold(), self.block());
        self.b.ins().brif(alone, next, &[], slow, &[]);
        self.enter(next);
        let at = self.name_in(p, site, name, slow);
        let (at, x) = (Spot::At(at, 0), Spot::Cell(x));
        let old = counted(elem).then(|| self.words(at, elem));
        let new = self.words(x, ty);
        self.write(new, at);
        if let Some(old) = old {
            self.write(old, x);
            self.drop_value(x, elem)
        }
        self.go(done);
        self.enter(slow);
        let args = [self.address(to), site, self.address(x)];
        self.outside(support::put_known as *const (), &args, None);
        self.go(done);
        self.enter(done)
    }
    /// Puts a value of its own, given its words, into an array of any values, which are stored
    /// like this. With a cell for it, the value takes the place of another one, which ends.
    /// Goes to `other` if the array cannot hold it that way.
    pub(super) fn put_loose(
        &mut self,
        [how, data, i]: [V; 3],
        [first, x]: [V; 2],
        cell: Option<usize>,
        other: Block,
    ) {
        let (mixed, numbers, copy) = (self.block(), self.block(), self.block());
        let done = self.block();
        let plain = self.b.ins().icmp_imm_u(IntCC::Equal, how, stored::MIXED);
        self.b.ins().brif(plain, mixed, &[], numbers, &[]);
        self.enter(mixed);
        let to = Spot::At(self.place(data, i, &Ty::Any), 0);
        let old = cell.map(|c| (self.words(to, &Ty::Any), Spot::Cell(c)));
        self.write([first, x], to);
        if let Some((old, c)) = old {
            self.write(old, c);
            self.drop_value(c, &Ty::Any)
        }
        self.go(done);
        self.enter(numbers);
        // The other bytes of the word mean nothing.
        let kind = self.b.ins().band_imm_u(first, 0xff);
        let [ints, reals] = [(stored::INT, tag::INT), (stored::REAL, tag::REAL)].map(|(s, t)| {
            let how = self.b.ins().icmp_imm_u(IntCC::Equal, how, s);
            let kind = self.b.ins().icmp_imm_u(IntCC::Equal, kind, t);
            self.b.ins().band(how, kind)
        });
        let fits = self.b.ins().bor(ints, reals);
        self.b.ins().brif(fits, copy, &[], other, &[]);
        self.enter(copy);
        let to = self.place(data, i, &Ty::Int);
        self.b.ins().store(FLAGS, x, to, 0);
        self.go(done);
        self.enter(done)
    }
    /// Gives a variable of any type a value, which must have the same type as the old one.
    pub(super) fn assign_any(&mut self, to: Spot, x: &'e Node) {
        let c = self.row([x].into_iter());
        let new = Spot::Cell(c);
        let (old, kind) = (self.tag(to), self.tag(new));
        // Each of these kinds is one type.
        let same = self.b.ins().icmp(IntCC::Equal, old, kind);
        let one = IntCC::UnsignedLessThan;
        let one = self.b.ins().icmp_imm_u(one, kind, tag::STRUCT);
        let good = self.b.ins().band(same, one);
        let (slow, done) = (self.cold(), self.block());
        self.b.ins().brif(good, done, &[], slow, &[]);
        self.enter(slow);
        let args = [
            self.ctx(),
            self.address(to),
            self.address(new),
            self.int(self.line as i64),
        ];
        let ok = self.ask(support::must_fit as *const (), &args);
        self.must(ok);
        self.go(done);
        self.enter(done);
        // The cell ends the old value.
        let olds = self.words(to, &Ty::Any);
        let news = self.words(new, &x.ty);
        self.write(news, to);
        if counted(&x.ty) {
            self.write(olds, new);
            self.disown(c);
            // Its type has the same name, but no more is known.
            self.own(c, &Ty::Any)
        }
    }
}
