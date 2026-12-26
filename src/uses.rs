// How the units of a program use their variables, for code that keeps the elements of arrays
// at hand. See `views.rs` for machine code and `rust.rs` for native programs.
use crate::code::{Act, Kind, Node, Step, Ty, Unit, Var, counted};
use crate::moves::same;

/// The type of what is in an array or Dict of this type.
pub fn inner(ty: &Ty) -> &Ty {
    match ty {
        Ty::List(t) | Ty::Dict(t) => t,
        _ => &Ty::Any,
    }
}
/// Whether no value of the type can have an array in it, or be one.
pub fn has_no_part(ty: &Ty) -> bool {
    !counted(ty) || *ty == Ty::Text
}

/// A new value for an element inside of an array that is in the array of a variable.
#[derive(Clone, Copy)]
pub struct Inside<'e> {
    /// The inner array.
    pub list: &'e Node,
    pub at: &'e Node,
    pub x: &'e Node,
}
impl<'e> Inside<'e> {
    /// Finds `v = set_at(v, i, set_at(v[i], at, x))`.
    pub fn of(v: usize, i: &Node, new: &'e Node) -> Option<Self> {
        let Kind::Changed(f, old, rest) = &new.kind else {
            return None;
        };
        let (Kind::Take(list), [at, x]) = (&old.kind, rest.as_slice()) else {
            return None;
        };
        let Kind::Element(p) = &list.kind else {
            return None;
        };
        let good = **f == *"set_at"
            && matches!(p[0].kind, Kind::Var(w) if w == v)
            && same(i, &p[1])
            && stays_known(i)
            && is_inside(list)
            && [&old.ty, &new.ty, inner(&p[0].ty)] == [&list.ty; 3]
            && at.ty == Ty::Int;
        good.then_some(Self { list, at, x })
    }
}

/// Whether it is an array inside of another value, and says how it stores its elements.
fn is_inside(x: &Node) -> bool {
    matches!(&x.ty, Ty::List(t) if !matches!(**t, Ty::Any | Ty::Never))
        && matches!(x.kind, Kind::Field(..) | Kind::Element(_))
}
/// The variable that has the value.
pub fn root(x: &Node) -> Option<usize> {
    match &x.kind {
        Kind::Var(v) => Some(*v),
        Kind::Checked(_, x) | Kind::Field(x, _) => root(x),
        Kind::Element(p) | Kind::Lookup(p, _) | Kind::AnyIndex(p) | Kind::AnyField(p) => {
            root(&p[0])
        }
        _ => None,
    }
}
/// The arrays inside of others that some steps need, and whether they change them.
pub fn needed<'e>(steps: &'e [Step], all: &mut Vec<(&'e Node, bool)>) {
    for (_, act) in steps {
        if let Act::SetAt(v, i, x) = act
            && let Some(inside) = Inside::of(*v, i, x)
        {
            all.push((inside.list, true))
        }
        for x in act.nodes() {
            needed_by(x, all)
        }
        for b in act.blocks() {
            needed(b, all)
        }
    }
}
pub fn needed_by<'e>(x: &'e Node, all: &mut Vec<(&'e Node, bool)>) {
    if let Kind::Element(p) = &x.kind
        && is_inside(&p[0])
    {
        all.push((&p[0], false))
    }
    for x in x.children() {
        needed_by(x, all)
    }
}
/// The variables that get another value in some steps. Not those of which only an element
/// inside of an array in them changes, because all arrays stay where they are then.
pub fn news(steps: &[Step], all: &mut Vec<usize>) {
    for (_, act) in steps {
        match act {
            Act::SetAt(v, i, x) if Inside::of(*v, i, x).is_some() => {}
            Act::Let(v, _)
            | Act::Assign(v, _)
            | Act::AssignAny(v, _)
            | Act::Push(v, _)
            | Act::SetAt(v, ..)
            | Act::Put(v, ..)
            | Act::Append(v, _)
            | Act::Update(v, ..)
            | Act::For(v, ..)
            | Act::Each(v, ..)
            | Act::Rows(v, ..) => all.push(*v),
            Act::If(..)
            | Act::While(..)
            | Act::Return(_)
            | Act::Break
            | Act::Continue
            | Act::Eval(_) => {}
        }
        for b in act.blocks() {
            news(b, all)
        }
    }
}
/// Whether it is less work to keep a number than to find it again.
pub fn is_kept(x: &Node) -> bool {
    matches!(x.ty, Ty::Int | Ty::Real | Ty::Bool)
        && matches!(
            x.kind,
            Kind::Calc(..)
                | Kind::Bits(..)
                | Kind::Float(_)
                | Kind::Math(..)
                | Kind::Power(_)
                | Kind::Whole(..)
                | Kind::Length(_)
                | Kind::Element(_)
                | Kind::Field(..)
                | Kind::Lookup(..)
                | Kind::Checked(..)
        )
}
/// Whether the number is at hand as soon as it was found once.
fn stays_known(x: &Node) -> bool {
    matches!(x.kind, Kind::Const(_) | Kind::Var(_) | Kind::Given(_)) || is_kept(x) && same(x, x)
}

/// How often a variable is used, as far as the program shows it.
#[derive(Clone, Copy, Default)]
pub struct Uses {
    pub reads: u64,
    pub changes: u64,
    pub pushes: u64,
    /// It gets another array.
    pub news: u64,
    /// Somebody gets the array who may keep it.
    pub lent: u64,
}
/// By unit and parameter: whether the unit may give the value one owner more.
pub type Keeps = Vec<Vec<bool>>;

/// What is in a loop counts this many times.
pub const ROUNDS: u64 = 8;

/// How often the unit uses each of its variables. `short` gives the same for the units that
/// are written out in place of their calls.
pub fn uses<'u>(
    unit: &Unit,
    keeps: &Keeps,
    short: impl Fn(usize) -> Option<&'u [Uses]>,
) -> Vec<Uses> {
    let there = |(i, v): (usize, &Var)| Uses {
        news: u64::from(v.outer || i < unit.args.len()),
        ..Uses::default()
    };
    let mut all = unit.vars.iter().enumerate().map(there).collect();
    let others = Others {
        keeps,
        short: &short,
    };
    count(&unit.body, 1, &others, &mut all);
    all
}
/// What is known about the units that one calls.
struct Others<'o, 'u> {
    keeps: &'o Keeps,
    short: &'o dyn Fn(usize) -> Option<&'u [Uses]>,
}
fn count(steps: &[Step], times: u64, others: &Others, all: &mut Vec<Uses>) {
    for (_, act) in steps {
        let inside = match act {
            Act::While(..) | Act::For(..) | Act::Each(..) | Act::Rows(..) => {
                times.saturating_mul(ROUNDS)
            }
            _ => times,
        };
        match act {
            Act::Let(v, _) | Act::Assign(v, _) | Act::Update(v, ..) => all[*v].news += times,
            Act::Push(v, _) => all[*v].pushes += times,
            // The array of the variable itself stays as it is.
            Act::SetAt(v, i, x) if Inside::of(*v, i, x).is_some() => {}
            Act::SetAt(v, ..) => all[*v].changes += times,
            Act::Each(v, ..) | Act::Rows(v, ..) => all[*v].news += inside,
            _ => {}
        }
        let each = matches!(act, Act::While(..));
        for x in act.nodes() {
            count_in(x, if each { inside } else { times }, others, all)
        }
        for b in act.blocks() {
            count(b, inside, others, all)
        }
    }
}
fn count_in(x: &Node, times: u64, others: &Others, all: &mut Vec<Uses>) {
    match &x.kind {
        Kind::Var(v) => all[*v].lent += times,
        Kind::Element(p) if let Kind::Var(v) = p[0].kind => {
            all[v].reads += times;
            count_in(&p[1], times, others, all)
        }
        // Only looks at it, or leaves the variable without its value.
        Kind::Length(x) | Kind::IsMissing(x) | Kind::Take(x) if let Kind::Var(_) = x.kind => {}
        Kind::Call(u, args, _) => {
            let inside = (others.short)(*u);
            for (i, x) in args.iter().enumerate() {
                match x.kind {
                    Kind::Var(v) if !others.keeps[*u][i] => {
                        if let Some(inside) = inside {
                            all[v].reads += times.saturating_mul(inside[i].reads)
                        }
                    }
                    _ => count_in(x, times, others, all),
                }
            }
        }
        Kind::Outside(_, args) | Kind::Join(args) if has_no_part(&x.ty) => {
            for x in args.iter().filter(|x| !matches!(x.kind, Kind::Var(_))) {
                count_in(x, times, others, all)
            }
        }
        _ => {
            for x in x.children() {
                count_in(x, times, others, all)
            }
        }
    }
}
pub fn keeps(units: &[&Unit]) -> Keeps {
    let mut all: Keeps = units.iter().map(|u| u.takes.clone()).collect();
    loop {
        let mut changed = false;
        for (u, unit) in units.iter().enumerate() {
            let uses = uses(unit, &all, |_| None);
            for (keeps, uses) in all[u].iter_mut().zip(uses) {
                changed |= !*keeps && uses.lent > 0;
                *keeps |= uses.lent > 0
            }
        }
        if !changed {
            return all;
        }
    }
}
