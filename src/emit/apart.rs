// Structs in registers.
//
// A struct needs a block of memory: somebody has to find a free one, write the kind and the
// number of each field, count its owners and give the block back. A variable whose struct has
// only numbers and is mostly used one field at a time needs none of that. Each field is then
// in a register of its own, like any other number.
//
// Whoever needs the whole struct gets a new block with the same numbers. Nobody can tell the
// difference, because a struct never changes and has no name of its own. So what is chosen
// here is only about speed.
use super::{calls::Back, *};
use crate::{code::Checks, uses::ROUNDS};

/// More fields would mostly be in memory anyway.
const MOST: usize = 8;

/// The registers for the fields of a struct that has only numbers.
pub(super) fn fields(ty: &Ty, types: &Types) -> Option<Vec<Type>> {
    let Ty::Struct(id) = ty else { return None };
    let all = &types.records[*id].fields;
    if all.is_empty() || all.len() > MOST {
        return None;
    }
    all.iter().map(register).collect()
}
/// Whether all that is given for the fields is known to be right.
fn fits(ty: &Ty, args: &[Node], checks: &Checks, types: &Types) -> bool {
    let Ty::Struct(id) = ty else { return false };
    let wanted = &types.records[*id].fields;
    checks.iter().all(Option::is_none)
        && args.len() == wanted.len()
        && args.iter().zip(wanted).all(|(x, t)| x.ty == *t)
}
/// The variable whose value this is.
fn variable(x: &Node) -> Option<usize> {
    match &x.kind {
        Kind::Var(v) => Some(*v),
        Kind::Take(x) => match x.kind {
            Kind::Var(v) => Some(v),
            _ => None,
        },
        _ => None,
    }
}

/// How a variable with a struct is used.
#[derive(Clone, Default)]
struct Use {
    /// How often it gets a struct that needs no block, and how often somebody needs its block.
    /// Some of these are after a test, so as many of both are still a gain.
    saves: u64,
    costs: u64,
    never: bool,
}
struct Finder<'f> {
    types: &'f Types,
    units: &'f [&'f Unit],
    short: &'f [bool],
    /// By unit and variable, for the units that are called.
    apart: &'f [Vec<bool>],
    unit: usize,
    all: Vec<Use>,
    /// The first variable gets the value of the second one so many times.
    copies: Vec<(usize, usize, u64)>,
}
/// Which variables of a unit have the fields of their structs in registers.
pub(super) fn find(
    unit: usize,
    units: &[&Unit],
    short: &[bool],
    apart: &[Vec<bool>],
    types: &Types,
) -> Vec<bool> {
    let vars = &units[unit].vars;
    let good = vars.iter().map(|v| fields(&v.ty, types).is_some());
    let mut good: Vec<_> = good.collect();
    if !good.contains(&true) {
        return good;
    }
    let mut f = Finder {
        types,
        units,
        short,
        apart,
        unit,
        all: vec![Use::default(); vars.len()],
        copies: vec![],
    };
    f.steps(&units[unit].body, 1);
    loop {
        let mut next = good.clone();
        for v in (0..vars.len()).filter(|v| good[*v]) {
            let Use {
                mut saves,
                mut costs,
                never,
            } = f.all[v];
            for &(to, from, times) in &f.copies {
                if to == v && good[from] {
                    saves += times
                }
                if from == v && !good[to] {
                    costs += times
                }
            }
            let given = short[unit] && v < units[unit].args.len();
            next[v] = !never && (saves > 0 && saves >= costs || given && costs == 0)
        }
        if next == good {
            return good;
        }
        good = next
    }
}
impl Finder<'_> {
    fn steps(&mut self, steps: &[Step], times: u64) {
        for (_, act) in steps {
            let inside = match act {
                Act::While(..) | Act::For(..) | Act::Each(..) | Act::Rows(..) => {
                    times.saturating_mul(ROUNDS)
                }
                _ => times,
            };
            match act {
                Act::Let(v, x) | Act::Assign(v, x) => {
                    match variable(x) {
                        Some(from) if x.ty == self.units[self.unit].vars[*v].ty => {
                            self.copies.push((*v, from, times));
                            continue;
                        }
                        _ => {}
                    }
                    if self.is_apart(x) {
                        self.all[*v].saves += times
                    }
                }
                // Such a function gives the numbers too.
                Act::Return(x) if self.short[self.unit] && variable(x).is_some() => continue,
                Act::Return(x) => {
                    // It happens only once.
                    self.node(x, 1);
                    continue;
                }
                Act::AssignAny(v, _)
                | Act::Push(v, _)
                | Act::SetAt(v, ..)
                | Act::Put(v, ..)
                | Act::Append(v, _)
                | Act::Update(v, ..)
                | Act::Each(v, ..)
                | Act::Rows(v, ..) => self.all[*v].never = true,
                _ => {}
            }
            let each = if matches!(act, Act::While(..)) {
                inside
            } else {
                times
            };
            for x in act.nodes() {
                self.node(x, each)
            }
            for b in act.blocks() {
                self.steps(b, inside)
            }
        }
    }
    /// Whether it makes a struct without a block.
    fn is_apart(&self, x: &Node) -> bool {
        match &x.kind {
            Kind::Make(_, args, checks) => {
                fields(&x.ty, self.types).is_some() && fits(&x.ty, args, checks, self.types)
            }
            Kind::Call(u, ..) => {
                self.short[*u]
                    && self.units[*u].result == x.ty
                    && fields(&x.ty, self.types).is_some()
            }
            _ => false,
        }
    }
    fn node(&mut self, x: &Node, times: u64) {
        if let Some(v) = variable(x) {
            return self.all[v].costs += times;
        }
        match &x.kind {
            Kind::Field(a, _) if variable(a).is_some() => return,
            Kind::Changed(_, a, _) if let Some(v) = variable(a) => self.all[v].never = true,
            Kind::Call(u, args, checks) if self.short[*u] => {
                for (i, x) in args.iter().enumerate() {
                    let free = checks[i].is_none()
                        && self.apart[*u][i]
                        && x.ty == self.units[*u].args[i]
                        && variable(x).is_some();
                    if !free {
                        self.node(x, times)
                    }
                }
                return;
            }
            _ => {}
        }
        for x in x.children() {
            self.node(x, times)
        }
    }
}

impl<'e> Emit<'e, '_, '_> {
    /// The number in `rooms` of a variable with fields in registers, if this is its value.
    fn room(&self, x: &Node) -> Option<usize> {
        match self.homes[variable(x)?] {
            Home::Apart(i) => Some(i),
            _ => None,
        }
    }
    /// Whether the fields are there, or can be found, without a block.
    pub(super) fn is_apart(&self, x: &Node) -> bool {
        if self.room(x).is_some() {
            return true;
        }
        let types = &*self.program.types;
        match &x.kind {
            Kind::Make(_, args, checks) => {
                fields(&x.ty, types).is_some() && fits(&x.ty, args, checks, types)
            }
            Kind::Call(u, ..) => {
                self.plan.short[*u]
                    && self.program.units[*u].unit.result == x.ty
                    && fields(&x.ty, types).is_some()
            }
            _ => false,
        }
    }
    /// The numbers in all fields of a struct of this type. What never gives a value, such as an
    /// element of an empty array, has another type.
    pub(super) fn parts(&mut self, x: &'e Node, wanted: &Ty) -> Vec<V> {
        if let Some(i) = self.room(x) {
            let vars = self.rooms[i].clone();
            return vars.into_iter().map(|v| self.b.use_var(v)).collect();
        }
        if self.is_apart(x) {
            match &x.kind {
                Kind::Make(_, args, _) => return args.iter().map(|x| self.number(x)).collect(),
                Kind::Call(u, args, checks) => return self.call_apart(*u, args, checks),
                _ => {}
            }
        }
        let s = self.seen(x);
        if self.open {
            self.parts_at(s, &x.ty)
        } else {
            self.no_parts(wanted)
        }
    }
    /// The same for a struct in a block.
    pub(super) fn parts_at(&mut self, s: Spot, ty: &Ty) -> Vec<V> {
        let types = fields(ty, self.program.types).expect("a struct of numbers");
        let Ty::Struct(id) = *ty else {
            unreachable!("only structs have fields")
        };
        let all = types.into_iter().enumerate();
        all.map(|(i, r)| {
            let at = self.field_of(s, id, i);
            self.load(r, at, 8)
        })
        .collect()
    }
    /// Numbers for a place that is never reached.
    pub(super) fn no_parts(&mut self, ty: &Ty) -> Vec<V> {
        let types = fields(ty, self.program.types).expect("a struct of numbers");
        let zero = |r| match r {
            F64 => self.b.ins().f64const(0.),
            r => self.b.ins().iconst(r, 0),
        };
        types.into_iter().map(zero).collect()
    }
    /// New registers with these numbers.
    pub(super) fn new_room(&mut self, parts: &[V]) -> Home {
        let vars = parts.iter().map(|&x| {
            let var = self.b.declare_var(self.b.func.dfg.value_type(x));
            self.b.def_var(var, x);
            var
        });
        let vars = vars.collect();
        self.rooms.push(vars);
        Home::Apart(self.rooms.len() - 1)
    }
    pub(super) fn set_room(&mut self, i: usize, parts: &[V]) {
        for (var, &x) in self.rooms[i].clone().into_iter().zip(parts) {
            self.b.def_var(var, x)
        }
    }
    /// The words of a struct in a new block.
    pub(super) fn gathered(&mut self, i: usize, ty: &Ty) -> [V; 2] {
        let Ty::Struct(id) = *ty else {
            unreachable!("only structs have fields")
        };
        let record = &self.program.types.records[id];
        let schema = record.schema.clone();
        let types = record.fields.clone();
        let p = self.new_block(schema.shape);
        let vars = self.rooms[i].clone();
        for ((var, ty), place) in vars.into_iter().zip(&types).zip(&schema.places) {
            let x = self.b.use_var(var);
            let to = Spot::At(p, (support::FIELDS + place * CELL) as i32);
            self.write_number(Some(x), ty, to)
        }
        [self.int(tag::STRUCT), p]
    }
    /// The whole struct of a variable with fields in registers, for somebody who needs it.
    pub(super) fn whole_struct(&mut self, x: &Node, to: Option<Spot>) -> Option<Got> {
        let i = self.room(x)?;
        let words = self.gathered(i, &x.ty);
        let place = self.result(to);
        self.write(words, place.0);
        Some(self.got(place, &x.ty))
    }
    /// Calls a function that is written out here and gives its struct as numbers.
    fn call_apart(&mut self, u: usize, args: &'e [Node], checks: &'e Checks) -> Vec<V> {
        let passed = self.arguments(u, args, checks);
        let done = self.block();
        let types = fields(&self.program.units[u].unit.result, self.program.types);
        let types = types.expect("a struct of numbers").into_iter();
        let parts = types.map(|r| self.b.append_block_param(done, r)).collect();
        self.open = self.write_out(u, passed, args, Back::Apart(done), None);
        self.enter(done);
        parts
    }
    /// `return` in such a function. False: it is another one.
    pub(super) fn give_apart(&mut self, x: &'e Node) -> bool {
        let Some(Within {
            back: Back::Apart(done),
            live,
            ..
        }) = self.within
        else {
            return false;
        };
        if x.ty != self.unit.result {
            // It never gives a value.
            self.eval(x, None);
            debug_assert!(!self.open, "{x:?} is no struct");
            return true;
        }
        let parts = self.parts(x, &x.ty);
        if self.open {
            self.drop_to(live);
            let parts: Vec<_> = parts.into_iter().map(Into::into).collect();
            self.b.ins().jump(done, &parts);
            if let Some(within) = &mut self.within {
                within.reached = true
            }
            self.closed()
        }
        true
    }
}
