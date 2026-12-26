// Values that nobody reads any more, which can be changed as they are instead of being copied.
// `xs = swap(xs, i, j)` gives the array away and gets it back, and `g = set_at(g, i, row)`
// puts a row back that was taken out of `g` before.
//
// Goes through each unit from its end to its start and knows what is still read later: a
// variable, or one part of what it holds. A value that is stored or changed while nobody
// needs its old place becomes `Kind::Take`, and the code then leaves an empty value there.
// Whether somebody else has the same value is only known when the code runs. It looks at the
// number of owners then, and copies as before if there are more.
use crate::code::{Act, Draft, Kind, Node, Step, Ty, Unit, address, counted, node};
use crate::{Value, text};
use std::collections::HashSet;

/// A step from a value to something inside it.
#[derive(Clone, Copy)]
enum Part<'a> {
    Field(usize),
    /// An element, or the value of a name in a Dict.
    At(&'a Node),
}
impl Part<'_> {
    /// Whether two of them can never be the same.
    fn differs(self, other: Self) -> bool {
        match (self, other) {
            (Part::Field(a), Part::Field(b)) => a != b,
            (Part::At(a), Part::At(b)) => match (&a.kind, &b.kind) {
                (Kind::Const(Value::Int(a)), Kind::Const(Value::Int(b))) => a != b,
                (Kind::Const(Value::String(a)), Kind::Const(Value::String(b))) => a != b,
                _ => false,
            },
            _ => false,
        }
    }
}
/// A variable, or something inside of what it holds.
#[derive(Clone)]
struct Place<'a> {
    var: usize,
    parts: Vec<Part<'a>>,
}
impl<'a> Place<'a> {
    /// None: the value is not in a variable.
    fn of(x: &'a Node) -> Option<Self> {
        let (base, part) = match &x.kind {
            Kind::Var(var) => {
                return Some(Self {
                    var: *var,
                    parts: vec![],
                });
            }
            Kind::Checked(_, x) => return Self::of(x),
            Kind::Field(x, i) => (&**x, Part::Field(*i)),
            Kind::Element(p) | Kind::Lookup(p, _) | Kind::AnyIndex(p) | Kind::AnyField(p) => {
                (&p[0], Part::At(&p[1]))
            }
            _ => return None,
        };
        let mut place = Self::of(base)?;
        place.parts.push(part);
        Some(place)
    }
    /// Whether one of them may be inside of the other, or both are the same.
    fn meets(&self, other: &Self) -> bool {
        let mut both = self.parts.iter().zip(&other.parts);
        self.var == other.var && !both.any(|(a, b)| a.differs(*b))
    }
}
/// What a place is found with, from left to right.
pub fn keys(x: &Node) -> Vec<&Node> {
    match &x.kind {
        Kind::Checked(_, x) | Kind::Field(x, _) => keys(x),
        Kind::Element(p) | Kind::Lookup(p, _) | Kind::AnyIndex(p) | Kind::AnyField(p) => {
            let mut all = keys(&p[0]);
            all.push(&p[1]);
            all
        }
        _ => vec![],
    }
}
/// Whether a value is checked on the way to the place, which the code for `Take` cannot do.
fn has_checks(x: &Node) -> bool {
    match &x.kind {
        Kind::Checked(..) => true,
        Kind::Field(x, _) => has_checks(x),
        Kind::Element(p) | Kind::Lookup(p, _) | Kind::AnyIndex(p) | Kind::AnyField(p) => {
            has_checks(&p[0])
        }
        _ => false,
    }
}
/// Whether the value is a new one, so that nobody else has it yet.
fn is_new(x: &Node) -> bool {
    match &x.kind {
        Kind::Checked(_, x) => is_new(x),
        Kind::Const(_)
        | Kind::Var(_)
        | Kind::Field(..)
        | Kind::Element(_)
        | Kind::Lookup(..)
        | Kind::AnyIndex(_)
        | Kind::AnyField(_) => false,
        _ => counted(&x.ty),
    }
}
/// Whether both give the same, as long as no variable in them changes. False for something that
/// gives another value each time, also when both are one.
pub fn same(a: &Node, b: &Node) -> bool {
    let alike = match (&a.kind, &b.kind) {
        (Kind::Const(a), Kind::Const(b)) => match (a, b) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::F64(a), Value::F64(b)) => a.to_bits() == b.to_bits(),
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            _ => false,
        },
        (Kind::Var(a), Kind::Var(b)) | (Kind::Given(a), Kind::Given(b)) => a == b,
        (Kind::Calc(a, _), Kind::Calc(b, _)) => a == b,
        (Kind::Bits(a, _), Kind::Bits(b, _)) => a == b,
        (Kind::Compare(a, _), Kind::Compare(b, _)) => a == b,
        (Kind::Field(_, a), Kind::Field(_, b)) => a == b,
        (Kind::Math(a, _), Kind::Math(b, _)) => a == b,
        (Kind::Whole(_, a), Kind::Whole(_, b)) => a == b,
        (Kind::Float(_), Kind::Float(_))
        | (Kind::Length(_), Kind::Length(_))
        | (Kind::IsMissing(_), Kind::IsMissing(_))
        | (Kind::Join(_), Kind::Join(_))
        | (Kind::Letter(_), Kind::Letter(_))
        | (Kind::Element(_), Kind::Element(_))
        | (Kind::Lookup(..), Kind::Lookup(..))
        | (Kind::AnyIndex(_), Kind::AnyIndex(_))
        | (Kind::AnyField(_), Kind::AnyField(_))
        | (Kind::Power(_), Kind::Power(_)) => true,
        (Kind::Checked(a, _), Kind::Checked(b, _)) => a == b,
        (Kind::Outside(a, _), Kind::Outside(b, _)) => a == b && text::signature(a).is_some(),
        _ => false,
    };
    if !alike {
        return false;
    }
    let (a, b) = (a.children(), b.children());
    a.len() == b.len() && a.into_iter().zip(b).all(|(a, b)| same(a, b))
}
pub fn mentions(x: &Node, var: usize) -> bool {
    matches!(x.kind, Kind::Var(v) if v == var) || x.children().iter().any(|x| mentions(x, var))
}

/// Something that is still read.
#[derive(Clone)]
struct Read<'a> {
    place: Place<'a>,
    /// The element, or value of a name, that gets a new value before that.
    but: Option<&'a Node>,
}
impl Read<'_> {
    /// Everything in a variable.
    fn all(var: usize) -> Self {
        Self {
            place: Place { var, parts: vec![] },
            but: None,
        }
    }
    /// Whether the other one is part of it.
    fn covers(&self, other: &Self) -> bool {
        let (mine, more) = (&self.place.parts, &other.place.parts);
        let same = |(a, b): (&Part, &Part)| match (a, b) {
            (Part::Field(a), Part::Field(b)) => a == b,
            (Part::At(a), Part::At(b)) => same(a, b),
            _ => false,
        };
        self.place.var == other.place.var
            && self.but.is_none()
            && mine.len() <= more.len()
            && mine.iter().zip(more).all(same)
    }
    /// Whether it needs what is in this place now.
    fn needs(&self, p: &Place) -> bool {
        let next = p.parts.get(self.place.parts.len());
        let replaced =
            matches!((self.but, next), (Some(but), Some(Part::At(key))) if same(but, key));
        self.place.meets(p) && !replaced
    }
}
/// What is still read at one place of the program.
#[derive(Clone, Default)]
struct Later<'a>(Vec<Read<'a>>);
impl<'a> Later<'a> {
    /// Parts of one variable that are told apart. With more of them all of it counts as read.
    const MOST: usize = 8;
    fn add(&mut self, new: Read<'a>) {
        if self.0.iter().any(|r| r.covers(&new)) {
            return;
        }
        let var = new.place.var;
        let count = self.0.iter().filter(|r| r.place.var == var).count();
        let all = new.place.parts.is_empty() && new.but.is_none();
        if all || count == Self::MOST {
            self.0.retain(|r| r.place.var != var);
            return self.0.push(Read::all(var));
        }
        self.0.push(new)
    }
    fn add_all(&mut self, more: &Self) {
        for r in &more.0 {
            self.add(r.clone())
        }
    }
    fn needs(&self, p: &Place) -> bool {
        self.0.iter().any(|r| r.needs(p))
    }
    /// The variable gets a new value here, so nobody reads the one before it. What is found
    /// with its help was at another place before.
    fn lose(&mut self, var: usize) {
        self.0.retain_mut(|r| {
            if r.place.var == var {
                return false;
            }
            let other = |p: &Part| matches!(p, Part::At(key) if mentions(key, var));
            if let Some(i) = r.place.parts.iter().position(other) {
                r.place.parts.truncate(i);
                r.but = None
            }
            r.but = r.but.filter(|key| !mentions(key, var));
            true
        })
    }
}

/// What is known about all units.
struct Finder {
    /// By unit and variable: whether somebody changes the value, or stores a part of it, so
    /// that it should have no other owner.
    wanted: Vec<Vec<bool>>,
    /// By unit and parameter: whether the unit takes the value.
    takes: Vec<Vec<bool>>,
    /// By unit and parameter: whether some call gives a value that nobody else needs.
    given: Vec<Vec<bool>>,
    /// The nodes that become something else, by their address.
    found: HashSet<usize>,
    /// Whether variables around a loop may lose their values before they get new ones.
    around: bool,
}
/// Goes through one unit.
struct Walk<'a, 'f> {
    all: &'f mut Finder,
    unit: usize,
    /// Whether the code may take the value of a variable.
    free: Vec<bool>,
    later: Later<'a>,
    /// What is read after `break` and after `continue`, for the loops around.
    loops: Vec<[Later<'a>; 2]>,
}
/// Finds all values in the units that can be taken, and all that can be changed as they are.
/// `around` says whether that also goes for variables around a loop.
pub fn find(units: &mut [Draft], around: bool) {
    let each = |f: &dyn Fn(&Unit) -> usize| -> Vec<Vec<bool>> {
        units.iter().map(|u| vec![false; f(&u.unit)]).collect()
    };
    let mut all = Finder {
        wanted: each(&|u| u.vars.len()),
        takes: each(&|u| u.args.len()),
        given: each(&|u| u.args.len()),
        found: HashSet::new(),
        around,
    };
    // Units take what they change, or give to others that take it.
    loop {
        let before = all.wanted.clone();
        all.walk(units);
        for (u, draft) in units.iter().enumerate() {
            for (i, ty) in draft.unit.args.iter().enumerate() {
                all.takes[u][i] = counted(ty) && all.wanted[u].get(i) == Some(&true)
            }
        }
        if all.wanted == before {
            break;
        }
    }
    // That is only worth it when somebody has a value to give. The interpreter always has
    // one for the function that it calls.
    let called = units.first().is_some_and(|u| !u.unit.name.is_empty());
    loop {
        for (u, given) in all.given.iter_mut().enumerate() {
            given.fill(called && u == 0)
        }
        all.found.clear();
        all.walk(units);
        let mut changed = false;
        for (takes, given) in all.takes.iter_mut().zip(&all.given) {
            for (takes, given) in takes.iter_mut().zip(given) {
                changed |= *takes && !given;
                *takes &= given
            }
        }
        if !changed {
            break;
        }
    }
    for (draft, takes) in units.iter_mut().zip(all.takes) {
        draft.unit.takes = takes;
        rewrite(&mut draft.unit.body, &all.found)
    }
}
impl Finder {
    fn walk(&mut self, units: &[Draft]) {
        for (u, draft) in units.iter().enumerate().filter(|(_, d)| !d.bad) {
            let mut free: Vec<_> = draft
                .unit
                .vars
                .iter()
                .map(|v| v.outer && self.around && *v.name != *crate::code::SOURCE)
                .collect();
            for (free, takes) in free.iter_mut().zip(&self.takes[u]) {
                *free = *takes
            }
            owned(&draft.unit.body, &mut free);
            let mut later = Later::default();
            // Whoever runs a loop goes on with the variables around it.
            for (var, _) in draft.unit.vars.iter().enumerate().filter(|(_, v)| v.outer) {
                later.0.push(Read::all(var))
            }
            let mut walk = Walk {
                all: self,
                unit: u,
                free,
                later,
                loops: vec![],
            };
            walk.steps(&draft.unit.body)
        }
    }
}
/// Finds the variables that have their value to themselves.
fn owned(steps: &[Step], free: &mut [bool]) {
    for (_, act) in steps {
        if let Act::Let(v, _) | Act::Rows(v, ..) = act {
            free[*v] = true
        }
        for b in act.blocks() {
            owned(b, free)
        }
    }
}
/// Adds all variables that some steps use.
fn used(steps: &[Step], later: &mut Later) {
    for (_, act) in steps {
        match act {
            Act::Push(v, _)
            | Act::SetAt(v, ..)
            | Act::Put(v, ..)
            | Act::Append(v, _)
            | Act::Update(v, ..)
            | Act::AssignAny(v, _) => later.add(Read::all(*v)),
            _ => {}
        }
        for x in act.nodes() {
            used_by(x, later)
        }
        for b in act.blocks() {
            used(b, later)
        }
    }
}
fn used_by(x: &Node, later: &mut Later) {
    if let Kind::Var(v) = x.kind {
        later.add(Read::all(v))
    }
    for x in x.children() {
        used_by(x, later)
    }
}
/// What a call does to its first argument when nobody else has it.
#[derive(PartialEq)]
enum Change {
    /// The value goes to the end.
    Push,
    /// The value replaces what was there.
    Set,
    Cut,
}
fn change(n: &str, args: &[Node]) -> Option<Change> {
    let types: Vec<_> = args.iter().map(|x| &x.ty).collect();
    Some(match (n, types.as_slice()) {
        ("push", [Ty::List(_) | Ty::Any, _]) => Change::Push,
        ("set_at", [Ty::List(_) | Ty::Any, Ty::Int | Ty::Any, _])
        | ("put", [Ty::Dict(_) | Ty::Any, Ty::Text | Ty::Any, _]) => Change::Set,
        ("slice", [Ty::List(_), Ty::Int, Ty::Int]) => Change::Cut,
        _ => return None,
    })
}
impl<'a> Walk<'a, '_> {
    /// How deep loops are inside each other when they are gone through twice.
    const DEEP: usize = 4;
    fn read(&mut self, place: Place<'a>) {
        self.later.add(Read { place, but: None })
    }
    fn steps(&mut self, steps: &'a [Step]) {
        for (_, act) in steps.iter().rev() {
            self.act(act)
        }
    }
    fn act(&mut self, act: &'a Act) {
        match act {
            Act::Let(v, x) | Act::Assign(v, x) => {
                self.later.lose(*v);
                self.moved(*v, x);
                self.inside(x)
            }
            Act::AssignAny(v, x) => {
                // The new value must have the type of the old one.
                self.changes(*v, None);
                self.own(x)
            }
            Act::Push(v, x) => {
                self.changes(*v, None);
                self.own(x)
            }
            Act::SetAt(v, i, x) => {
                self.changes(*v, Some(i));
                self.lent(i);
                self.own(x);
                self.inside(i)
            }
            Act::Put(v, k, x) => {
                self.changes(*v, Some(k));
                self.lent(k);
                self.own(x);
                self.inside(k)
            }
            Act::Append(v, args) | Act::Update(v, _, args) => {
                self.changes(*v, None);
                self.look(args)
            }
            Act::If(c, a, b) => {
                let after = self.later.clone();
                self.steps(a);
                let other = std::mem::replace(&mut self.later, after);
                self.steps(b);
                self.later.add_all(&other);
                self.inside(c)
            }
            Act::While(c, b) => self.rounds(None, Some(c), b),
            Act::For(v, a, z, b) => {
                self.rounds(Some(*v), None, b);
                self.inside(z);
                self.inside(a)
            }
            Act::Each(v, list, from, b) => {
                self.rounds(Some(*v), None, b);
                self.inside(from);
                // The loop has an owner of its own for the array.
                self.inside(list)
            }
            Act::Rows(v, path, b) => {
                self.rounds(Some(*v), None, b);
                if let Some(x) = path {
                    self.inside(x)
                }
            }
            Act::Return(x) => {
                // Nobody goes on with the variables of the function.
                self.later = Later::default();
                self.take(x);
                self.inside(x)
            }
            Act::Break | Act::Continue => {
                if let Some(around) = self.loops.last() {
                    let to = usize::from(matches!(act, Act::Continue));
                    self.later = around[to].clone()
                }
            }
            Act::Eval(x) => self.inside(x),
        }
    }
    /// A statement that changes the value of a variable, or one part of it.
    fn changes(&mut self, var: usize, but: Option<&'a Node>) {
        self.later.lose(var);
        self.later.add(Read {
            place: Place { var, parts: vec![] },
            but,
        });
        self.all.wanted[self.unit][var] = true
    }
    /// The rounds of a loop, with a variable that is new in each of them or a condition.
    fn rounds(&mut self, var: Option<usize>, condition: Option<&'a Node>, b: &'a [Step]) {
        let after = self.later.clone();
        // At most this is read later, whatever the rounds do.
        used(b, &mut self.later);
        if let Some(c) = condition {
            used_by(c, &mut self.later)
        }
        let times = if self.loops.len() < Self::DEEP { 2 } else { 1 };
        for _ in 0..times {
            // At the end of a round, and after the last one.
            self.loops.push([after.clone(), self.later.clone()]);
            self.steps(b);
            self.loops.pop();
            if let Some(v) = var {
                self.later.lose(v)
            }
            self.later.add_all(&after);
            if let Some(c) = condition {
                self.inside(c)
            }
        }
    }
    /// What happens while a value is found. Whoever gets one that is still in a variable
    /// says for how long.
    fn inside(&mut self, x: &'a Node) {
        if let Some(place) = Place::of(x) {
            self.read(place);
            for key in keys(x).into_iter().rev() {
                self.inside(key)
            }
            return;
        }
        match &x.kind {
            Kind::Checked(_, x) => self.inside(x),
            // Each part is stored before the next one is found.
            Kind::Make(_, parts, _) => {
                for x in parts.iter().rev() {
                    // Most likely the rest of a struct of which one field changes.
                    if matches!(x.kind, Kind::Field(..)) && x.ty != Ty::Text {
                        self.wish(x)
                    }
                    self.own(x)
                }
            }
            Kind::List(parts) => {
                for x in parts.iter().rev() {
                    self.own(x)
                }
            }
            Kind::Dict(parts) => {
                for (_, x) in parts.iter().rev() {
                    self.own(x)
                }
            }
            Kind::Attempt(x) => self.own(x),
            Kind::Call(u, args, _) => self.call(*u, args),
            Kind::Outside(n, args) => {
                if !change(n, args).is_some_and(|c| self.changed(x, &c, &args[0], &args[1..])) {
                    self.look(args)
                }
            }
            Kind::Join(parts) => {
                if !self.longer(x, parts) {
                    self.look(parts)
                }
            }
            Kind::Dead(parts) | Kind::Interpret(_, parts) => self.look(parts),
            _ => {
                let parts = x.children();
                for x in &parts {
                    self.lent(x)
                }
                for x in parts.into_iter().rev() {
                    self.inside(x)
                }
            }
        }
    }
    /// The value stays where it is, and somebody looks at it there.
    fn lent(&mut self, x: &'a Node) {
        if let Some(place) = Place::of(x).filter(|_| counted(&x.ty)) {
            self.read(place)
        }
    }
    /// Values that somebody looks at when all of them are there.
    fn look(&mut self, all: &'a [Node]) {
        for x in all {
            self.lent(x)
        }
        for x in all.iter().rev() {
            self.inside(x)
        }
    }
    /// A value that is stored somewhere else as soon as it is found.
    fn own(&mut self, x: &'a Node) {
        // Text rarely changes, and one owner more costs no more than taking it.
        if x.ty != Ty::Text {
            self.take(x);
        }
        self.inside(x)
    }
    /// The place of a value, if nobody reads it later. The code can only take it from there
    /// if it is no number and has no checks on the way.
    fn last(&self, x: &'a Node) -> Option<Place<'a>> {
        let place = Place::of(x).filter(|_| counted(&x.ty) && !has_checks(x))?;
        (!self.later.needs(&place)).then_some(place)
    }
    fn take(&mut self, x: &'a Node) -> bool {
        if let Kind::Checked(_, x) = &x.kind {
            return self.take(x);
        }
        let good = self.last(x).is_some_and(|p| self.free[p.var]);
        if good {
            self.all.found.insert(address(x));
        }
        good
    }
    /// The variable of a value should have it to itself, if nobody reads it later.
    fn wish(&mut self, x: &'a Node) {
        if let Some(place) = self.last(x) {
            self.all.wanted[self.unit][place.var] = true
        }
    }
    /// The value of a variable, which is taken from another place if that is worth it.
    fn moved(&mut self, var: usize, x: &'a Node) {
        let mut inner = x;
        while let Kind::Checked(_, x) = &inner.kind {
            inner = x
        }
        if self.all.wanted[self.unit][var] {
            self.wish(inner);
            self.take(inner);
        }
    }
    /// A function of the program. It looks at its arguments until it ends, and those that it
    /// takes are taken last.
    fn call(&mut self, u: usize, args: &'a [Node]) {
        for (i, x) in args.iter().enumerate() {
            if !self.all.takes[u][i] {
                continue;
            }
            let mut good = is_new(x);
            if let Some(place) = self.last(x) {
                let meets = |(j, x): (usize, &'a Node)| {
                    j != i
                        && counted(&x.ty)
                        && Place::of(x).is_some_and(|other| other.meets(&place))
                };
                if !args.iter().enumerate().any(meets) {
                    self.all.wanted[self.unit][place.var] = true;
                    good = self.take(x)
                }
            }
            self.all.given[u][i] |= good
        }
        self.look(args)
    }
    /// Whether the call can change its first argument instead of a copy.
    fn changed(&mut self, x: &'a Node, change: &Change, base: &'a Node, rest: &'a [Node]) -> bool {
        let last = rest.len() - 1;
        let place = match self.last(base) {
            Some(place) => {
                // The name for `put` is still read when the Dict was taken.
                let meets = |x: &'a Node| {
                    counted(&x.ty) && Place::of(x).is_some_and(|other| other.meets(&place))
                };
                if *change == Change::Set && meets(&rest[0]) {
                    return false;
                }
                self.all.wanted[self.unit][place.var] = true;
                if !self.take(base) {
                    return false;
                }
                Some(place)
            }
            None if is_new(base) => None,
            None => return false,
        };
        self.all.found.insert(address(x));
        if *change == Change::Set {
            self.lent(&rest[0])
        }
        if let Some(place) = place {
            let but = (*change == Change::Set).then(|| &rest[0]);
            self.later.add(Read { place, but })
        }
        for (i, x) in rest.iter().enumerate().rev() {
            if i == last && *change != Change::Cut {
                self.own(x)
            } else {
                self.inside(x)
            }
        }
        self.inside(base);
        true
    }
    /// Whether more text can go to the end of the first one instead of a copy.
    fn longer(&mut self, x: &'a Node, parts: &'a [Node]) -> bool {
        let [base, rest @ ..] = parts else {
            return false;
        };
        let Some(place) = self.last(base).filter(|_| !rest.is_empty()) else {
            return false;
        };
        let meets =
            |x: &'a Node| counted(&x.ty) && Place::of(x).is_some_and(|other| other.meets(&place));
        // Text that stays short has just enough room in a copy.
        if base.ty != Ty::Text || rest.iter().any(meets) || !self.again(&place) {
            return false;
        }
        self.all.wanted[self.unit][place.var] = true;
        if !self.take(base) {
            return false;
        }
        self.all.found.insert(address(x));
        self.read(place);
        self.look(rest);
        self.inside(base);
        true
    }
    /// Whether the value may get longer more than once: it is part of another one, or the
    /// function got it from somewhere.
    fn again(&self, place: &Place) -> bool {
        !place.parts.is_empty() || place.var < self.all.takes[self.unit].len()
    }
}
/// Changes the nodes that were found.
fn rewrite(steps: &mut [Step], found: &HashSet<usize>) {
    fn inside(x: &mut Node, found: &HashSet<usize>) {
        let here = found.contains(&address(x));
        for x in x.children_mut() {
            inside(x, found)
        }
        if !here {
            return;
        }
        let first = |mut all: Vec<Node>| (Box::new(all.remove(0)), all);
        x.kind = match std::mem::replace(&mut x.kind, Kind::Random) {
            Kind::Outside(n, args) => {
                let (base, rest) = first(args);
                Kind::Changed(n, base, rest)
            }
            Kind::Join(parts) => {
                let (base, rest) = first(parts);
                Kind::Changed("+".into(), base, rest)
            }
            place => Kind::Take(Box::new(node(x.ty.clone(), place))),
        }
    }
    for (_, act) in steps {
        for x in act.nodes_mut() {
            inside(x, found)
        }
        for b in act.blocks_mut() {
            rewrite(b, found)
        }
    }
}
