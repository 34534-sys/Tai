// Loops and functions with a type for every value, from which machine code is made.
//
// A variable keeps the name of its type for life, so most types follow from the program and
// the values that go in. What an array holds may only show later in the program, so all of
// it is gone through again until nothing new is found. A type that cannot be known is `Any`,
// and then the code looks at the value when it runs, as the interpreter does.
//
// Whatever is not understood here gives None, and the interpreter runs it. Nothing here may
// give another result or another error than the interpreter does.
use super::*;
use crate::ir::{Math, Op, Test};
pub type Structs = HashMap<String, Rc<Schema>>;

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Ty {
    /// No value ever gets here.
    #[default]
    Never,
    Unit,
    Int,
    Real,
    Bool,
    Text,
    /// What all elements are. It says nothing about how the array stores them.
    List(Box<Ty>),
    Dict(Box<Ty>),
    /// The number of its record.
    Struct(usize),
    Any,
}
// The struct of values has the same name.
use Ty::Struct;
use Ty::*;
impl Ty {
    // Types inside each other, so that `xs = push(xs, xs)` comes to an end.
    const DEEPEST: usize = 4;
    fn depth(&self) -> usize {
        match self {
            List(t) | Dict(t) => 1 + t.depth(),
            _ => 0,
        }
    }
    fn within(self) -> Box<Self> {
        Box::new(if self.depth() < Self::DEEPEST {
            self
        } else {
            Any
        })
    }
    pub fn list(self) -> Self {
        List(self.within())
    }
    pub fn dict(self) -> Self {
        Dict(self.within())
    }
    /// The type of a value that has one of the two types.
    pub fn join(self, other: &Self) -> Self {
        match (self, other) {
            (Never, x) => x.clone(),
            (x, Never) => x,
            (x, y) if x == *y => x,
            (List(a), List(b)) => a.join(b).list(),
            (Dict(a), Dict(b)) => a.join(b).dict(),
            _ => Any,
        }
    }
    /// Whether every value of the other type is one of this type.
    pub fn covers(&self, other: &Self) -> bool {
        self.clone().join(other) == *self
    }
    /// Without what the elements are.
    pub fn general(self) -> Self {
        match self {
            List(_) => Any.list(),
            Dict(_) => Any.dict(),
            t => t,
        }
    }
    /// Whether it says everything about the value.
    pub fn exact(&self) -> bool {
        match self {
            List(t) | Dict(t) => t.exact(),
            t => !matches!(t, Any | Never),
        }
    }
}
/// Whether values of the type may have owners. All others are only numbers.
pub fn counted(ty: &Ty) -> bool {
    !matches!(ty, Never | Unit | Int | Real | Bool)
}
/// What is known about a struct type.
pub struct Record {
    pub schema: Rc<Schema>,
    /// In the order of the declaration.
    pub fields: Vec<Ty>,
}
#[derive(Default)]
pub struct Types {
    pub records: Vec<Record>,
}
impl Types {
    fn record(&mut self, schema: &Rc<Schema>, structs: &Structs) -> usize {
        let known = |r: &Record| Rc::ptr_eq(&r.schema, schema);
        if let Some(i) = self.records.iter().position(known) {
            return i;
        }
        let id = self.records.len();
        // Known before its fields are, because they may hold the same type.
        self.records.push(Record {
            schema: schema.clone(),
            fields: vec![],
        });
        let fields = schema.fields.iter().map(|(_, t)| self.named(t, structs));
        self.records[id].fields = fields.collect();
        id
    }
    /// The type that a program writes this way.
    pub fn named(&mut self, name: &str, structs: &Structs) -> Ty {
        let (base, elem) = collection(name);
        match base {
            "Int" => Int,
            "Float64" => Real,
            "Bool" => Bool,
            "String" => Text,
            "Unit" => Unit,
            "Array" => self.named(elem, structs).list(),
            "Dict" => self.named(elem, structs).dict(),
            // Hidden text has this name too, so only a look at the value tells.
            crate::secret::TYPE => Any,
            _ => match structs.get(base) {
                Some(schema) => Struct(self.record(schema, structs)),
                None => Any,
            },
        }
    }
    /// The type of a value. Looks at no more than `left` values inside it.
    pub fn of(&mut self, v: &Value, structs: &Structs, left: &mut usize) -> Ty {
        match v {
            Value::Int(_) => Int,
            Value::F64(_) => Real,
            Value::Bool(_) => Bool,
            Value::String(_) => Text,
            Value::Unit => Unit,
            Value::Array(b) => match b.as_ref() {
                b if b.len() == 0 => Never.list(),
                Buffer::Int(_) => Int.list(),
                Buffer::Real(_) => Real.list(),
                Buffer::Bool(_) => Bool.list(),
                Buffer::Mixed(v) => self.all(v.iter(), structs, left).list(),
                Buffer::Categories(..) => Text.list(),
                b if !Self::complete(b, left) => Any.list(),
                Buffer::MaybeInt(_) => Int.list(),
                Buffer::MaybeReal(_) => Real.list(),
                Buffer::MaybeCategories(..) => Text.list(),
            },
            Value::Dict(d) => {
                let values = d.unordered().iter().map(|(_, x)| x);
                self.all(values, structs, left).dict()
            }
            Value::Struct(s) => match structs.get(s.shape().name) {
                Some(schema) if std::ptr::eq(schema.shape, s.shape()) => {
                    Struct(self.record(schema, structs))
                }
                _ => Any,
            },
            _ => Any,
        }
    }
    /// Whether nothing is missing in an array that has room for that. False also when that
    /// takes a look at more than `left` values.
    fn complete(b: &Buffer, left: &mut usize) -> bool {
        if b.len() > *left {
            return false;
        }
        *left -= b.len();
        b.complete()
    }
    fn all<'a>(
        &mut self,
        values: impl ExactSizeIterator<Item = &'a Value>,
        structs: &Structs,
        left: &mut usize,
    ) -> Ty {
        if values.len() > *left {
            return Any;
        }
        *left -= values.len();
        let mut ty = Never;
        for x in values {
            ty = ty.join(&self.of(x, structs, left));
            if ty == Any {
                break;
            }
        }
        ty
    }
    /// Whether a value has the type. False also when that takes a look at more than `left`
    /// values inside it, and then nothing is left.
    pub fn fits(&self, v: &Value, ty: &Ty, left: &mut usize) -> bool {
        match (v, ty) {
            (_, Any)
            | (Value::Int(_), Int)
            | (Value::F64(_), Real)
            | (Value::Bool(_), Bool)
            | (Value::String(_), Text)
            | (Value::Unit, Unit) => true,
            (Value::Array(b), List(t)) => match (b.as_ref(), &**t) {
                (_, Any) | (Buffer::Int(_), Int) | (Buffer::Real(_), Real) => true,
                (Buffer::Bool(_), Bool) | (Buffer::Categories(..), Text) => true,
                (b, _) if b.len() == 0 => true,
                (Buffer::MaybeInt(_), Int)
                | (Buffer::MaybeReal(_), Real)
                | (Buffer::MaybeCategories(..), Text) => {
                    Self::enough(b.len(), left) && b.complete()
                }
                (Buffer::Mixed(v), t) => self.all_fit(v.iter(), t, left),
                _ => false,
            },
            (Value::Dict(d), Dict(t)) => {
                **t == Any || self.all_fit(d.unordered().iter().map(|(_, x)| x), t, left)
            }
            (Value::Struct(s), Struct(i)) => std::ptr::eq(s.shape(), self.records[*i].schema.shape),
            _ => false,
        }
    }
    fn all_fit<'a>(
        &self,
        mut values: impl ExactSizeIterator<Item = &'a Value>,
        ty: &Ty,
        left: &mut usize,
    ) -> bool {
        Self::enough(values.len(), left) && values.all(|x| self.fits(x, ty, left))
    }
    /// Whether so many values may be looked at.
    fn enough(count: usize, left: &mut usize) -> bool {
        let rest = left.checked_sub(count);
        *left = rest.unwrap_or(0);
        rest.is_some()
    }
    /// The name that a value of this type has, unless it depends on the value.
    pub fn name(&self, ty: &Ty) -> Option<&str> {
        Some(match ty {
            Never | Any => return None,
            Unit => "Unit",
            Int => "Int",
            Real => "Float64",
            Bool => "Bool",
            Text => "String",
            List(_) => "Array",
            Dict(_) => "Dict",
            Struct(i) => self.records[*i].schema.shape.kind,
        })
    }
    /// Whether values of the type pass `Value::check`. None: it depends on the value.
    pub fn passes(&self, ty: &Ty, wanted: &str) -> Option<bool> {
        if wanted.is_empty() || *ty == Never {
            return Some(true);
        }
        if let Struct(i) = ty
            && self.records[*i].schema.shape.name == wanted
        {
            return Some(true);
        }
        let name = self.name(ty)?;
        let (base, elem) = collection(wanted);
        if base != name {
            return Some(false);
        }
        match ty {
            List(t) | Dict(t) if !elem.is_empty() => match self.passes(t, elem) {
                Some(true) => Some(true),
                // It may be empty.
                _ => None,
            },
            _ => Some(true),
        }
    }
    /// The type of a value that has the first type and passed a check for the second.
    pub fn narrow(&mut self, ty: Ty, wanted: &str, structs: &Structs) -> Ty {
        if wanted.is_empty() {
            return ty;
        }
        let named = self.named(wanted, structs);
        if named.covers(&ty) { ty } else { named }
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub ty: Ty,
    pub kind: Kind,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bits {
    And,
    Or,
    Xor,
    Left,
    Right,
}
impl Bits {
    fn named(n: &str) -> Self {
        match n {
            "bit_and" => Self::And,
            "bit_or" => Self::Or,
            "bit_xor" => Self::Xor,
            "shift_left" => Self::Left,
            _ => Self::Right,
        }
    }
}
pub type Pair = Box<[Node; 2]>;
/// The type that each value must have, unless it is known to have it.
pub type Checks = Vec<Option<Rc<str>>>;
/// Parts are evaluated from left to right.
#[derive(Debug, Clone)]
pub enum Kind {
    Const(Value),
    Var(usize),
    /// A number that was given when the code was entered.
    Given(usize),
    /// Two Ints or two Floats.
    Calc(Op, Pair),
    /// An Int as a Float.
    Float(Box<Node>),
    /// Two Ints, two Floats or two Bools.
    Compare(Test, Pair),
    /// Whether two texts are the same, or are not.
    Same(bool, Pair),
    And(Pair),
    Or(Pair),
    Not(Box<Node>),
    /// Texts one after another, and what is printed for other values.
    Join(Vec<Node>),
    /// Of a text, an array, a Dict or any value.
    Length(Box<Node>),
    /// The array, or text, and the number.
    Element(Pair),
    Letter(Pair),
    /// Whether a name is in a Dict. Both may be any value.
    Has(Pair),
    /// Whether it is `na()`.
    IsMissing(Box<Node>),
    /// A name in a Dict, and whether the program wrote it as a field.
    Lookup(Pair, bool),
    /// A field of a struct, by its number in the declaration.
    Field(Box<Node>, usize),
    /// A struct. The checks happen after all parts are there.
    Make(usize, Vec<Node>, Checks),
    List(Vec<Node>),
    Dict(Vec<(Rc<str>, Node)>),
    Math(Math, Box<Node>),
    Power(Pair),
    /// Two Ints as rows of bits.
    Bits(Bits, Pair),
    /// An Int from a Float: whether to the nearest one.
    Whole(Box<Node>, bool),
    Random,
    /// Another unit. The checks happen after all arguments are there.
    Call(usize, Vec<Node>, Checks),
    /// The value, which must have this type.
    Checked(Rc<str>, Box<Node>),
    /// What `attempt` says about the value.
    Attempt(Box<Node>),
    /// The value of a place that nobody reads again before it gets a new one. An empty value
    /// stays there. See `moves`.
    Take(Box<Node>),
    /// `push`, `set_at`, `put`, `slice` or `+` with a first value that is changed as it is
    /// when nobody else has it. That happens after all others are there.
    Changed(Rc<str>, Box<Node>, Vec<Node>),
    // The rest works on any values, as the interpreter does.
    AnyCalc(Op, Pair),
    AnyTest(Test, Pair),
    AnyIndex(Pair),
    /// With a constant name.
    AnyField(Pair),
    /// `sum` or `mean` of a column.
    Column(Rc<str>, Box<Node>, Rc<str>),
    /// A built-in function.
    Outside(Rc<str>, Vec<Node>),
    /// A function of the program that the interpreter runs.
    Interpret(Rc<str>, Vec<Node>),
    /// `serve` and the like, with a call of the function of the program. What it is called
    /// with is `Given`.
    Caller(Rc<str>, Vec<Node>, Box<Node>),
    /// One of the parts never gives a value.
    Dead(Vec<Node>),
}
#[derive(Debug, Clone)]
pub enum Act {
    Let(usize, Node),
    Assign(usize, Node),
    /// The type is only known when it runs.
    AssignAny(usize, Node),
    // In these the variable, the number and the name may be any value. It fails with others.
    Push(usize, Node),
    SetAt(usize, Node, Node),
    Put(usize, Node, Node),
    /// The pieces are those of `Join`.
    Append(usize, Vec<Node>),
    /// `+` on any value, or one of the others where it always fails.
    Update(usize, Rc<str>, Vec<Node>),
    If(Node, Vec<Step>, Vec<Step>),
    While(Node, Vec<Step>),
    For(usize, Node, Node, Vec<Step>),
    /// Through an array, from the given number on.
    Each(usize, Node, Node, Vec<Step>),
    /// Through the rows of a CSV file, which is open already when there is no path.
    Rows(usize, Option<Node>, Vec<Step>),
    Return(Node),
    Break,
    Continue,
    Eval(Node),
}
/// A line of the program and what happens there. Errors get no line when it is 0.
pub type Step = (usize, Act);
#[derive(Debug, Clone, Default)]
pub struct Var {
    pub name: Rc<str>,
    pub ty: Ty,
    mutable: bool,
    /// The type that the program gives, when it says what the elements are.
    pub guard: Option<Rc<str>>,
    /// Lives outside the loop.
    pub outer: bool,
    /// Gets a new value after it was made.
    pub written: bool,
    /// Where its type is remembered.
    key: usize,
}
/// One piece of machine code: a loop, or a function with arguments of certain types.
#[derive(Debug, Clone, Default)]
pub struct Unit {
    pub name: Rc<str>,
    /// Parameters come first.
    pub args: Vec<Ty>,
    pub vars: Vec<Var>,
    pub body: Vec<Step>,
    /// What `return` gives, or the end of the function.
    pub result: Ty,
    /// The parameters whose values the unit takes. They must be in cells of their own.
    pub takes: Vec<bool>,
}
/// Finds the variables around a loop.
pub type Around<'a> = dyn Fn(&str) -> Option<&'a Binding> + 'a;
/// What to make code for.
#[derive(Clone, Copy)]
pub enum Root<'a> {
    Function(&'a str, &'a [Ty]),
    /// A loop with its block, and whether it is in a function.
    Loop(Through<'a>, &'a Block, &'a Around<'a>, bool),
    /// A program, all of whose functions are known.
    Whole(&'a Block),
}
/// How much to find out about what is in arrays and Dicts.
#[derive(Clone, Copy)]
pub struct Look {
    /// The most values to look at.
    pub most: usize,
    /// Nothing, so that the code is good for all of them.
    pub general: bool,
    /// Whether somebody may look at the variables around a loop after an error.
    pub lasting: bool,
}
#[derive(Clone, Copy)]
pub enum Through<'a> {
    /// With the variable of the loop.
    Range(&'a Rc<str>),
    /// Also with the array.
    List(&'a Rc<str>, &'a Value),
    /// The rest of a CSV file.
    Rows(&'a Rc<str>),
    While(&'a Expr),
}
/// The name of the variable that holds the array of a loop. No program can write it.
pub const SOURCE: &str = "for in";

/// Units that call each other.
pub struct Program<'a> {
    functions: &'a ir::Functions,
    structs: &'a Structs,
    pub types: &'a mut Types,
    root: Root<'a>,
    look: Look,
    /// What the variables around the loop hold.
    around: HashMap<Rc<str>, Ty>,
    pub units: Vec<Draft>,
}
#[derive(Default)]
pub struct Draft {
    pub unit: Unit,
    /// Types of variables so far, by the address of the statement that makes them.
    facts: HashMap<usize, Ty>,
    /// Contains something that only the interpreter runs.
    pub bad: bool,
}
impl<'a> Program<'a> {
    // The interpreter runs what needs more than that. A whole program has no limits: types only
    // grow, and they are not deeper than `Ty::DEEPEST`, so the passes come to an end.
    const PASSES: usize = 32;
    const MOST_UNITS: usize = 64;
    const MOST_NODES: usize = 6000;
    // Of one function, for arguments of other types. One more takes any elements.
    const MOST_FORMS: usize = 6;
    /// None: only the interpreter can run it.
    pub fn new(
        root: Root<'a>,
        functions: &'a ir::Functions,
        structs: &'a Structs,
        types: &'a mut Types,
        look: Look,
    ) -> Option<Self> {
        let mut all = Self {
            functions,
            structs,
            types,
            root,
            look,
            around: HashMap::new(),
            units: vec![Draft::default()],
        };
        if let Root::Function(name, args) = root {
            all.units[0].unit.name = shared(name);
            all.units[0].unit.args = args.to_vec()
        }
        let mut changed = false;
        let mut i = 0;
        while i < all.units.len() {
            changed |= all.go_through(i);
            i += 1
        }
        for pass in 1.. {
            if all.units[0].bad || pass > Self::PASSES && !all.whole() {
                return None;
            }
            if !changed {
                break;
            }
            // A function comes after the first one that calls it. From the last one on, what
            // it gives is known there in the same pass.
            changed = false;
            for i in (0..all.units.len()).rev() {
                changed |= all.go_through(i)
            }
        }
        moves::find(&mut all.units, !look.lasting);
        Some(all)
    }
    /// Whether it found something new.
    fn go_through(&mut self, i: usize) -> bool {
        if self.units[i].bad {
            return false;
        }
        let known = self.units.len();
        let draft = &mut self.units[i];
        let (name, args) = (draft.unit.name.clone(), draft.unit.args.clone());
        let old = draft.unit.result.clone();
        let facts = std::mem::take(&mut draft.facts);
        let root = self.root;
        let mut maker = Maker {
            facts,
            result: old.clone(),
            all: self,
            outer: None,
            answers: true,
            vars: vec![],
            scopes: vec![vec![]],
            changed: false,
            size: 0,
        };
        let body = match root {
            Root::Loop(through, body, outer, answers) if i == 0 => {
                maker.outer = Some(outer);
                maker.answers = answers;
                maker.around(through, body)
            }
            Root::Whole(body) if i == 0 => {
                maker.answers = false;
                maker.block(body)
            }
            _ => maker.function(&name, &args),
        };
        let Maker {
            facts,
            result,
            vars,
            changed,
            ..
        } = maker;
        let new = result != old;
        let draft = &mut self.units[i];
        draft.facts = facts;
        draft.bad = body.is_none();
        draft.unit = Unit {
            name,
            args,
            vars,
            body: body.unwrap_or_default(),
            result,
            takes: vec![],
        };
        changed || new || draft.bad || self.units.len() > known
    }
    pub fn function(&self, name: &str) -> &Rc<Function> {
        &self.functions[name]
    }
    fn whole(&self) -> bool {
        matches!(self.root, Root::Whole(_))
    }
    /// The type of a variable around the loop.
    fn outer(&mut self, n: &Rc<str>, x: &Value, guard: Option<&str>) -> Ty {
        if let Some(ty) = self.around.get(n) {
            return ty.clone();
        }
        let named = guard.map(|t| self.types.named(t, self.structs));
        let ty = match named {
            Some(ty) if ty.exact() => ty,
            _ => {
                let ty = self.types.of(x, self.structs, &mut self.look.most);
                if self.look.general { ty.general() } else { ty }
            }
        };
        self.around.insert(n.clone(), ty.clone());
        ty
    }
    /// The unit for a call with arguments of these types.
    fn unit(&mut self, name: &Rc<str>, args: Vec<Ty>) -> Option<usize> {
        if let Some(i) = self.form(name, &args) {
            return Some(i);
        }
        let forms = self.units.iter().filter(|u| u.unit.name == *name).count();
        let full = self.units.len() >= Self::MOST_UNITS || forms > Self::MOST_FORMS;
        if full && !self.whole() {
            return None;
        }
        if forms < Self::MOST_FORMS {
            return Some(self.add(name, args));
        }
        let args: Vec<_> = if forms < 4 * Self::MOST_FORMS {
            args.into_iter().map(Ty::general).collect()
        } else {
            vec![Any; args.len()]
        };
        let known = self.form(name, &args);
        Some(known.unwrap_or_else(|| self.add(name, args)))
    }
    fn form(&self, name: &str, args: &[Ty]) -> Option<usize> {
        let same = |u: &Draft| *u.unit.name == *name && u.unit.args == args;
        self.units.iter().position(same)
    }
    fn add(&mut self, name: &Rc<str>, args: Vec<Ty>) -> usize {
        let unit = Unit {
            name: name.clone(),
            args,
            ..Unit::default()
        };
        self.units.push(Draft {
            unit,
            ..Draft::default()
        });
        self.units.len() - 1
    }
}

/// Goes through one unit.
struct Maker<'m, 'a> {
    all: &'m mut Program<'a>,
    facts: HashMap<usize, Ty>,
    result: Ty,
    /// Variables around a loop.
    outer: Option<&'a Around<'a>>,
    /// Whether `return` is allowed.
    answers: bool,
    vars: Vec<Var>,
    /// The variables of each block, innermost last.
    scopes: Vec<Vec<usize>>,
    changed: bool,
    size: usize,
}
pub fn node(ty: Ty, kind: Kind) -> Node {
    Node { ty, kind }
}
fn constant(v: Value) -> Node {
    let ty = match v {
        Value::Int(_) => Int,
        Value::F64(_) => Real,
        Value::Bool(_) => Bool,
        Value::String(_) => Text,
        _ => Any,
    };
    node(ty, Kind::Const(v))
}
fn pair(a: Node, b: Node) -> Pair {
    Box::new([a, b])
}
/// An Int or a Float as a Float.
fn float(x: Node) -> Node {
    match (&x.ty, &x.kind) {
        (Real, _) => x,
        (_, Kind::Const(Value::Int(i))) => constant(Value::F64(*i as f64)),
        _ => node(Real, Kind::Float(Box::new(x))),
    }
}
pub fn address<T>(x: &T) -> usize {
    std::ptr::from_ref(x).addr()
}
impl Maker<'_, '_> {
    fn declare(&mut self, new: Var) -> usize {
        // What was found in earlier rounds.
        let ty = self.facts.remove(&new.key).unwrap_or_default();
        let ty = ty.join(&new.ty);
        self.facts.insert(new.key, ty.clone());
        self.vars.push(Var { ty, ..new });
        self.vars.len() - 1
    }
    /// A variable that the program cannot change.
    fn fixed(&mut self, name: &Rc<str>, ty: Ty) -> usize {
        self.declare(Var {
            name: name.clone(),
            ty,
            key: address(name),
            ..Var::default()
        })
    }
    /// The variable also holds values of this type.
    fn grow(&mut self, v: usize, ty: &Ty) {
        let var = &mut self.vars[v];
        var.written = true;
        if !var.ty.covers(ty) {
            var.ty = std::mem::take(&mut var.ty).join(ty);
            self.facts.insert(var.key, var.ty.clone());
            self.changed = true
        }
    }
    fn find(&mut self, n: &Rc<str>) -> Option<usize> {
        let mut own = self.scopes.iter().rev().flat_map(|s| s.iter().rev());
        if let Some(&v) = own.find(|&&v| self.vars[v].name == *n) {
            return Some(v);
        }
        let (x, mutable, guard) = (self.outer?)(n)?;
        let ty = self.all.outer(n, x, guard.as_deref());
        let v = self.declare(Var {
            name: n.clone(),
            ty,
            mutable: *mutable,
            guard: guard.clone(),
            outer: true,
            written: false,
            // Equal names have one address, and nothing else is there.
            key: n.as_ptr().addr(),
        });
        self.scopes[0].push(v);
        Some(v)
    }
    /// The whole loop that is the root.
    fn around(&mut self, through: Through, body: &Block) -> Option<Vec<Step>> {
        let given = |i| node(Int, Kind::Given(i));
        let act = match through {
            Through::Range(n) => {
                let x = self.fixed(n, Int);
                Act::For(x, given(0), given(1), self.scope(body, Some(x))?)
            }
            Through::List(n, list) => {
                let name = shared(SOURCE);
                let ty = self.all.outer(&name, list, None);
                let List(elem) = &ty else { return None };
                let x = self.fixed(n, (**elem).clone());
                let source = self.declare(Var {
                    name,
                    ty: ty.clone(),
                    outer: true,
                    ..Var::default()
                });
                let body = self.scope(body, Some(x))?;
                Act::Each(x, node(ty, Kind::Var(source)), given(0), body)
            }
            Through::Rows(n) => self.rows(n, None, body)?,
            Through::While(c) => {
                let c = self.test(c)?;
                Act::While(c, self.scope(body, None)?)
            }
        };
        Some(vec![(0, act)])
    }
    /// A loop through the rows of a CSV file.
    fn rows(&mut self, n: &Rc<str>, path: Option<Node>, body: &Block) -> Option<Act> {
        let x = self.fixed(n, Text.list());
        Some(Act::Rows(x, path, self.scope(body, Some(x))?))
    }
    fn function(&mut self, name: &str, args: &[Ty]) -> Option<Vec<Step>> {
        let f = self.all.functions.get(name)?.clone();
        for ((n, _), ty) in f.0.iter().zip(args) {
            let v = self.fixed(n, ty.clone());
            self.scopes[0].push(v)
        }
        let body = self.block(&f.2)?;
        if !ends(&body) {
            self.answer(&Unit)
        }
        Some(body)
    }
    fn answer(&mut self, ty: &Ty) {
        self.result = std::mem::take(&mut self.result).join(ty)
    }
    /// A block with variables of its own, one of which may be there already.
    fn scope(&mut self, b: &Block, with: Option<usize>) -> Option<Vec<Step>> {
        self.scopes.push(with.into_iter().collect());
        let steps = self.block(b);
        self.scopes.pop();
        steps
    }
    fn block(&mut self, b: &Block) -> Option<Vec<Step>> {
        let mut steps = vec![];
        for (line, s) in b {
            // The definitions of a whole program are known already.
            if self.all.whole() && matches!(s, Stmt::Struct(..) | Stmt::Def(..)) {
                continue;
            }
            steps.push((*line, self.step(s)?))
        }
        Some(steps)
    }
    fn step(&mut self, s: &Stmt) -> Option<Act> {
        Some(match s {
            Stmt::Import(_) | Stmt::Struct(..) | Stmt::Def(..) => return None,
            Stmt::Bind(n, mutable, t, e) => {
                if !mutable
                    && t.is_empty()
                    && !n.is_own()
                    && let Some(v) = self.find(&n.name)
                {
                    return self.change(v, n, e);
                }
                if let Some(scope) = self.scopes.last()
                    && scope.iter().any(|&v| self.vars[v].name == n.name)
                {
                    return None;
                }
                let x = self.expr(e)?;
                let x = self.checked(x, t);
                let guard = if t.is_empty() {
                    self.guard(e)
                } else {
                    t.contains('<').then(|| Rc::from(t.as_str()))
                };
                let v = self.declare(Var {
                    name: n.name.clone(),
                    ty: x.ty.clone(),
                    mutable: *mutable,
                    guard,
                    key: address(s),
                    ..Var::default()
                });
                self.scopes.last_mut()?.push(v);
                Act::Let(v, x)
            }
            Stmt::Set(n, e) => {
                let v = self.find(&n.name)?;
                return self.change(v, n, e);
            }
            Stmt::Return(e) => {
                if !self.answers {
                    return None;
                }
                let x = self.expr(e)?;
                self.answer(&x.ty);
                Act::Return(x)
            }
            Stmt::Break => Act::Break,
            Stmt::Continue => Act::Continue,
            Stmt::Eval(e) => Act::Eval(self.expr(e)?),
            Stmt::If(c, yes, no) => {
                let c = self.test(c)?;
                Act::If(c, self.scope(yes, None)?, self.scope(no, None)?)
            }
            Stmt::While(_, c, b) => Act::While(self.test(c)?, self.scope(b, None)?),
            Stmt::For(_, n, a, z, b) => {
                let a = self.expr(a)?;
                let a = self.checked(a, "Int");
                let z = self.expr(z)?;
                let z = self.checked(z, "Int");
                let x = self.fixed(n, Int);
                Act::For(x, a, z, self.scope(b, Some(x))?)
            }
            Stmt::Each(_, n, source, b) => {
                if let Some(path) = source.csv_path().ok()? {
                    let path = self.expr(path)?;
                    return self.rows(n, Some(path), b);
                }
                let source = self.expr(source)?;
                let source = self.checked(source, "Array");
                let ty = match &source.ty {
                    List(t) => (**t).clone(),
                    _ => Never,
                };
                let x = self.fixed(n, ty);
                let body = self.scope(b, Some(x))?;
                Act::Each(x, source, constant(Value::Int(0)), body)
            }
        })
    }
    /// The type that `Vm::bind` remembers for a variable without one in the program.
    fn guard(&mut self, e: &Expr) -> Option<Rc<str>> {
        match e {
            Expr::Name(n) => {
                let v = self.find(&n.name)?;
                self.vars[v].guard.clone()
            }
            Expr::Call(n, _) if &**n == "parallel_map" => Some(Rc::from("Array<Int>")),
            Expr::Call(n, _) => data::signature(n)
                .map(|s| s.1)
                .or_else(|| self.all.functions.get(&**n).map(|f| f.1.as_str()))
                .filter(|ty| ty.contains('<'))
                .map(Rc::from),
            _ => None,
        }
    }
    /// A new value for a variable.
    fn change(&mut self, v: usize, n: &Word, e: &Expr) -> Option<Act> {
        let var = &self.vars[v];
        // It fails, but only after the value is there.
        if !var.mutable {
            return None;
        }
        let (ty, guard) = (var.ty.clone(), var.guard.clone());
        // An operator on some value may be one on a text.
        let base = if matches!(ty, Text | Any) {
            "String"
        } else {
            ""
        };
        if let Some((op, args)) = e.update_of(n, base) {
            return self.update(v, op, args);
        }
        let x = self.expr(e)?;
        if ty == Any && guard.is_none() {
            self.vars[v].written = true;
            return Some(Act::AssignAny(v, x));
        }
        let wanted = match guard {
            Some(t) => t,
            None => Rc::from(self.all.types.name(&ty).unwrap_or_default()),
        };
        let x = self.checked(x, &wanted);
        self.grow(v, &x.ty);
        // `s = s + a + b` need not copy what is there already.
        if let Kind::Join(parts) = &x.kind
            && matches!(parts[0].kind, Kind::Var(first) if first == v)
        {
            return Some(Act::Append(v, parts[1..].to_vec()));
        }
        Some(Act::Assign(v, x))
    }
    /// `x = push(x, ...)` and the like, which change the value in place.
    fn update(&mut self, v: usize, op: &str, args: &[Expr]) -> Option<Act> {
        let mut args = self.exprs(args)?;
        let op = named_change(op, args.first());
        if let Some(guard) = self.vars[v].guard.clone()
            && let Some(last) = args.pop()
        {
            args.push(self.checked(last, collection(&guard).1))
        }
        self.vars[v].written = true;
        let ty = self.vars[v].ty.clone();
        Some(match (op, &ty, args.as_slice()) {
            // In an earlier pass, before the type of the variable is known.
            (_, Never, _) => Act::Eval(node(Never, Kind::Dead(args))),
            ("push", List(_) | Any, [x]) => {
                self.grow(v, &x.ty.clone().list());
                Act::Push(v, args.pop()?)
            }
            ("set_at", List(_) | Any, [i, x]) if matches!(i.ty, Int | Any) => {
                self.grow(v, &x.ty.clone().list());
                let x = args.pop()?;
                Act::SetAt(v, args.pop()?, x)
            }
            ("put", Dict(_) | Any, [k, x]) if matches!(k.ty, Text | Any) => {
                self.grow(v, &x.ty.clone().dict());
                let x = args.pop()?;
                Act::Put(v, args.pop()?, x)
            }
            ("+", Text, [x]) if x.ty == Text => Act::Append(v, pieces(args.pop()?)),
            _ => {
                // It fails, unless the type of the variable or of an operand is not known.
                if let Some(x) = args.last() {
                    let ty = match ty {
                        List(_) => x.ty.clone().list(),
                        Dict(_) => x.ty.clone().dict(),
                        t => t,
                    };
                    self.grow(v, &ty)
                }
                Act::Update(v, op.into(), args)
            }
        })
    }
    /// The value, checked when it runs if it may have another type.
    fn checked(&mut self, x: Node, wanted: &str) -> Node {
        let all = &mut self.all;
        if all.types.passes(&x.ty, wanted) == Some(true) {
            return x;
        }
        let ty = all.types.narrow(x.ty.clone(), wanted, all.structs);
        node(ty, Kind::Checked(wanted.into(), Box::new(x)))
    }
    fn test(&mut self, e: &Expr) -> Option<Node> {
        let x = self.expr(e)?;
        Some(self.checked(x, "Bool"))
    }
    fn exprs(&mut self, v: &[Expr]) -> Option<Vec<Node>> {
        v.iter().map(|e| self.expr(e)).collect()
    }
    fn expr(&mut self, e: &Expr) -> Option<Node> {
        self.size += 1;
        if self.size > Program::MOST_NODES && !self.all.whole() {
            return None;
        }
        let x = self.open(e)?;
        // A part that gives no value ends everything around it.
        if !matches!(x.kind, Kind::Dead(_)) && x.parts().iter().any(|p| p.ty == Never) {
            let parts = x.parts().into_iter().cloned().collect();
            return Some(node(Never, Kind::Dead(parts)));
        }
        Some(x)
    }
    fn open(&mut self, e: &Expr) -> Option<Node> {
        Some(match e {
            Expr::Lit(v) => constant(v.clone()),
            Expr::Name(n) => {
                let v = self.find(&n.name)?;
                node(self.vars[v].ty.clone(), Kind::Var(v))
            }
            Expr::Not(a) => {
                let a = self.test(a)?;
                node(Bool, Kind::Not(Box::new(a)))
            }
            Expr::Binary(op, a, b) => match op {
                Operator::And => node(Bool, Kind::And(pair(self.test(a)?, self.test(b)?))),
                Operator::Or => node(Bool, Kind::Or(pair(self.test(a)?, self.test(b)?))),
                Operator::Calc(op) => calc(*op, self.expr(a)?, self.expr(b)?),
                Operator::Test(test) => compare(*test, self.expr(a)?, self.expr(b)?),
            },
            Expr::Array(items) => {
                let items = self.exprs(items)?;
                let ty = items.iter().fold(Never, |t, x| t.join(&x.ty));
                node(ty.list(), Kind::List(items))
            }
            Expr::Dict(items) => {
                let twice =
                    |(i, (k, _)): (usize, &(Rc<str>, _))| items[..i].iter().any(|x| x.0 == *k);
                if items.iter().enumerate().any(twice) {
                    return None;
                }
                let items = items
                    .iter()
                    .map(|(k, e)| Some((k.clone(), self.expr(e)?)))
                    .collect::<Option<Vec<_>>>()?;
                let ty = items.iter().fold(Never, |t, (_, x)| t.join(&x.ty));
                node(ty.dict(), Kind::Dict(items))
            }
            Expr::Field(a, k) => {
                let a = self.expr(a)?;
                let name = constant(Value::String((&**k).into()));
                match &a.ty {
                    // Only `match` reads what is in a case of an `enum`.
                    Struct(id) if !self.all.types.records[*id].schema.shape.is_case() => {
                        let record = &self.all.types.records[*id];
                        let field = record.schema.fields.iter().position(|f| f.0 == *k);
                        match field {
                            Some(i) => node(record.fields[i].clone(), Kind::Field(Box::new(a), i)),
                            None => node(Any, Kind::AnyField(pair(a, name))),
                        }
                    }
                    Dict(t) => {
                        let ty = (**t).clone();
                        node(ty, Kind::Lookup(pair(a, name), true))
                    }
                    _ => node(Any, Kind::AnyField(pair(a, name))),
                }
            }
            Expr::Index(a, i) => {
                let (a, i) = (self.expr(a)?, self.expr(i)?);
                match (&a.ty, &i.ty) {
                    (List(t), _) => {
                        let ty = (**t).clone();
                        let i = self.checked(i, "Int");
                        node(ty, Kind::Element(pair(a, i)))
                    }
                    (Text, _) => {
                        let i = self.checked(i, "Int");
                        node(Text, Kind::Letter(pair(a, i)))
                    }
                    (Dict(t), Text) => node((**t).clone(), Kind::Lookup(pair(a, i), false)),
                    _ => node(Any, Kind::AnyIndex(pair(a, i))),
                }
            }
            Expr::Call(n, args) => return self.call(n, args),
            Expr::Fn(n, taken) => {
                if let Some(v) = self.find(&n.name) {
                    return Some(node(self.vars[v].ty.clone(), Kind::Var(v)));
                }
                let mut args = vec![constant(Value::String((&*n.name).into()))];
                args.append(&mut self.exprs(taken)?);
                node(Any, Kind::Interpret(shared(higher::MAKE), args))
            }
            Expr::Apply(f, n, args) => {
                let f = self.expr(f)?;
                if !matches!(f.ty, Any | Never) && !n.is_empty() {
                    return self.call(n, args);
                }
                let mut all = vec![f];
                all.append(&mut self.exprs(args)?);
                let name = shared(&format!("{}{n}", higher::CALL));
                node(Any, Kind::Interpret(name, all))
            }
            Expr::Named(..) => return None,
        })
    }
    fn call(&mut self, n: &Word, args: &[Expr]) -> Option<Node> {
        // The same order as in `Vm::meaning`.
        if matches!(
            &**n,
            "window" | "window_test" | "serve" | "serve_n" | "parallel_map" | "csv_rows"
        ) {
            return self.caller(&n.name, args);
        }
        if let (parser::PAIRS | parser::PAIR_KEY | parser::PAIR_VALUE, [all, rest @ ..]) =
            (&**n, args)
        {
            // With a known type nothing is left to do for an Array, and little for a Dict.
            let x = self.expr(all)?;
            match (&**n, rest, &x.ty) {
                (parser::PAIRS, _, List(_)) => return Some(x),
                (parser::PAIRS, _, Dict(_)) => return Some(built_in(&shared("keys"), vec![x])),
                (parser::PAIR_KEY, [_, i], List(_)) => return self.expr(i),
                (parser::PAIR_KEY, [k, _], Dict(_)) => return self.expr(k),
                (parser::PAIR_VALUE, [x], List(_)) => return self.expr(x),
                (parser::PAIR_VALUE, [k], Dict(_)) => {
                    return self.expr(&Expr::Index(Box::new(all.clone()), Box::new(k.clone())));
                }
                _ => {}
            }
        }
        if n == parser::PART
            && let [a, Expr::Lit(Value::String(key))] = args
        {
            let a = self.expr(a)?;
            if let Struct(id) = a.ty {
                let record = &self.all.types.records[id];
                let mut fields = record.schema.fields.iter();
                let i = fields.position(|f| *f.0 == *key.as_str())?;
                return Some(node(record.fields[i].clone(), Kind::Field(Box::new(a), i)));
            }
            let key = constant(Value::String(key.clone()));
            return Some(built_in(&n.name, vec![a, key]));
        }
        if n == parser::IS_CASE
            && let [a, Expr::Lit(Value::String(case))] = args
        {
            let a = self.expr(a)?;
            if let Struct(id) = a.ty {
                let shape = self.all.types.records[id].schema.shape;
                let of = parser::case_of(case).map(|x| x.0);
                if Some(shape.kind) == of && matches!(a.kind, Kind::Var(_)) {
                    return Some(constant(Value::Bool(shape.name == case.as_str())));
                }
            }
            let case = constant(Value::String(case.clone()));
            return Some(built_in(&n.name, vec![a, case]));
        }
        if n == "attempt" {
            let [e] = args else { return None };
            let x = self.expr(e)?;
            return Some(node(Any.dict(), Kind::Attempt(Box::new(x))));
        }
        let user = !check::reserved(n);
        if user && let Some(schema) = self.all.structs.get(&**n).cloned() {
            if args.len() != schema.fields.len() {
                return None;
            }
            let args = self.exprs(args)?;
            let types = &mut self.all.types;
            let id = types.record(&schema, self.all.structs);
            let checks = args
                .iter()
                .zip(&schema.fields)
                .map(|(x, (_, t))| {
                    (types.passes(&x.ty, t) != Some(true)).then(|| Rc::from(t.as_str()))
                })
                .collect();
            return Some(node(Struct(id), Kind::Make(id, args, checks)));
        }
        if user && let Some(f) = self.all.functions.get(&**n).cloned() {
            if args.len() != f.0.len() {
                return None;
            }
            let args = self.exprs(args)?;
            return Some(self.own(&n.name, &f, args));
        }
        if matches!(&**n, "sum" | "mean")
            && let Some((base, key)) = column_read(args)
        {
            let v = self.find(&shared(base))?;
            if self.vars[v].ty == Any {
                let base = node(Any, Kind::Var(v));
                let kind = Kind::Column(n.name.clone(), Box::new(base), shared(key));
                return Some(node(Any, kind));
            }
        }
        let args = self.exprs(args)?;
        if higher::gives(n).is_some() {
            // `filter` is for tables too, and what it gets then is an array.
            let given = match (&**n, args.as_slice()) {
                ("map", _) => Any.list(),
                ("filter", [_, f]) if matches!(f.ty, List(_)) => {
                    return Some(built_in(&n.name, args));
                }
                ("filter" | "sort_by", [xs, _]) if matches!(xs.ty, List(_)) => xs.ty.clone(),
                _ => Any,
            };
            if &**n != "filter" || args.len() == 2 {
                return Some(node(given, Kind::Interpret(n.name.clone(), args)));
            }
        }
        Some(built_in(&n.name, args))
    }
    /// A built-in function that calls one of the program again and again. Only a whole program
    /// goes on inside of it.
    fn caller(&mut self, n: &Rc<str>, args: &[Expr]) -> Option<Node> {
        if !self.all.whole() {
            return None;
        }
        let mut int = |e: &Expr| {
            let x = self.expr(e)?;
            Some(self.checked(x, "Int"))
        };
        let (inputs, key, given, ty) = match (&**n, args) {
            ("parallel_map", [a, z, Expr::Name(key)]) => {
                (vec![int(a)?, int(z)?], &**key, Int, Int.list())
            }
            ("serve" | "serve_n", _) => {
                let (port, count, key) = server_args(n, args).ok()?;
                let mut inputs = vec![int(port)?];
                if let Some(e) = count {
                    inputs.push(int(e)?)
                }
                (inputs, key, Any.dict(), Unit)
            }
            ("window" | "window_test", _) => {
                let (config, events, key) = window_args(n, args).ok()?;
                let mut inputs = vec![self.expr(config)?];
                if let Some(e) = events {
                    inputs.push(self.expr(e)?)
                }
                (inputs, key, Any.dict(), Any)
            }
            _ => return None,
        };
        let f = self.all.functions.get(key)?.clone();
        let call = self.own(&shared(key), &f, vec![node(given, Kind::Given(0))]);
        let kind = Kind::Caller(n.clone(), inputs, Box::new(call));
        Some(node(ty, kind))
    }
    /// A call of a function of the program.
    fn own(&mut self, n: &Rc<str>, f: &Function, args: Vec<Node>) -> Node {
        // Types that are not known yet would only make more units.
        if args.iter().any(|x| x.ty == Never) {
            return node(Never, Kind::Dead(args));
        }
        let (mut types, mut checks) = (vec![], vec![]);
        for ((_, t), x) in f.0.iter().zip(&args) {
            let all = &mut self.all;
            let passes = all.types.passes(&x.ty, t) == Some(true);
            checks.push((!passes).then(|| Rc::from(t.as_str())));
            // Fewer forms when the program says everything.
            let given = all.types.named(t, all.structs);
            types.push(if given.exact() {
                given
            } else {
                all.types.narrow(x.ty.clone(), t, all.structs)
            })
        }
        match self.all.unit(n, types) {
            Some(u) if !self.all.units[u].bad => {
                let ty = self.all.units[u].unit.result.clone();
                self.checked(node(ty, Kind::Call(u, args, checks)), &f.1)
            }
            _ => {
                let ty = if f.1.is_empty() {
                    Any
                } else {
                    self.all.types.named(&f.1, self.all.structs)
                };
                node(ty, Kind::Interpret(n.clone(), args))
            }
        }
    }
}
/// Whether nothing comes after the block.
fn ends(b: &[Step]) -> bool {
    match b.last() {
        Some((_, Act::Return(_))) => true,
        Some((_, Act::Eval(x))) => x.ty == Never,
        Some((_, Act::If(_, yes, no))) => ends(yes) && ends(no),
        _ => false,
    }
}
/// What to put one after another for a text.
fn pieces(x: Node) -> Vec<Node> {
    match x.kind {
        Kind::Join(parts) => parts,
        _ => vec![x],
    }
}
fn calc(op: Op, a: Node, b: Node) -> Node {
    if let (Kind::Const(x), Kind::Const(y)) = (&a.kind, &b.kind)
        && let Ok(v) = op.on(x.clone(), y.clone())
    {
        return constant(v);
    }
    match (&a.ty, &b.ty) {
        (Int, Int) => node(Int, Kind::Calc(op, pair(a, b))),
        (Int | Real, Int | Real) => node(Real, Kind::Calc(op, pair(float(a), float(b)))),
        (Text, Text) if op == Op::Add => {
            let mut parts = pieces(a);
            parts.append(&mut pieces(b));
            node(Text, Kind::Join(parts))
        }
        _ => node(Any, Kind::AnyCalc(op, pair(a, b))),
    }
}
fn compare(test: Test, a: Node, b: Node) -> Node {
    let equal = matches!(test, Test::Equal | Test::NotEqual);
    match (&a.ty, &b.ty) {
        (Int, Int) => node(Bool, Kind::Compare(test, pair(a, b))),
        (Bool, Bool) if equal => node(Bool, Kind::Compare(test, pair(a, b))),
        (Int | Real, Int | Real) => node(Bool, Kind::Compare(test, pair(float(a), float(b)))),
        (Text, Text) if equal => node(Bool, Kind::Same(test == Test::Equal, pair(a, b))),
        _ => node(Bool, Kind::AnyTest(test, pair(a, b))),
    }
}
/// The function that changes a value like this. With a place of a known type `xs[i] = v` is
/// `set_at` or `put`.
fn named_change<'n>(op: &'n str, place: Option<&Node>) -> &'n str {
    match place.map(|x| &x.ty) {
        Some(Text) if op == SET_ITEM => "put",
        Some(ty) if op == SET_ITEM && !matches!(ty, Any | Never) => "set_at",
        _ => op,
    }
}
/// A call of a built-in function.
fn built_in(n: &Rc<str>, mut args: Vec<Node>) -> Node {
    let known = named_change(n, args.get(1));
    let n = &if *known == **n {
        n.clone()
    } else {
        known.into()
    };
    let types: Vec<_> = args.iter().map(|x| x.ty.clone()).collect();
    match (&**n, types.as_slice()) {
        ("len", [Text | List(_) | Dict(_) | Any]) => {
            let x = args.remove(0);
            return node(Int, Kind::Length(Box::new(x)));
        }
        ("str", [Text]) => return args.remove(0),
        ("str", [_]) => return node(Text, Kind::Join(args)),
        ("random", []) => return node(Real, Kind::Random),
        ("na", []) => return constant(Value::Missing),
        ("is_na", [Int | Real | Bool | Text | List(_) | Dict(_) | Any]) => {
            return node(Bool, Kind::IsMissing(Box::new(args.remove(0))));
        }
        ("has", [Dict(_) | Any, Text | Any]) => {
            let k = args.remove(1);
            return node(Bool, Kind::Has(pair(args.remove(0), k)));
        }
        ("pow", [Int | Real, Int | Real]) => {
            let y = float(args.remove(1));
            return node(Real, Kind::Power(pair(float(args.remove(0)), y)));
        }
        ("bit_and" | "bit_or" | "bit_xor" | "shift_left" | "shift_right", [Int, Int]) => {
            let y = args.remove(1);
            return node(Int, Kind::Bits(Bits::named(n), pair(args.remove(0), y)));
        }
        ("bit_not", [Int]) => {
            let all = constant(Value::Int(-1));
            return node(Int, Kind::Bits(Bits::Xor, pair(args.remove(0), all)));
        }
        ("int" | "round", [Int]) => return args.remove(0),
        ("int" | "round", [Real]) => {
            let x = args.remove(0);
            return node(Int, Kind::Whole(Box::new(x), &**n == "round"));
        }
        (_, [Int | Real]) => {
            if let Some(f) = Math::parse(n) {
                let x = float(args.remove(0));
                return match f {
                    Math::Real => x,
                    f => node(Real, Kind::Math(f, Box::new(x))),
                };
            }
        }
        _ => {}
    }
    node(answer_of(n, &types), Kind::Outside(n.clone(), args))
}
/// The type of what a built-in function gives, where that is worth knowing. The code makes
/// sure that it is true.
fn answer_of(n: &str, args: &[Ty]) -> Ty {
    match (n, args) {
        ("fail" | parser::MISSED, _) => Never,
        (parser::IS_CASE, _) => Bool,
        ("slice", [t @ (Text | List(_)), ..]) => t.clone(),
        ("push", [List(t), x]) | ("set_at", [List(t), _, x]) => t.clone().join(x).list(),
        ("put", [Dict(t), _, x]) => t.clone().join(x).dict(),
        ("sort", [t @ List(_)]) => t.clone(),
        ("max" | "min", [List(t)]) if matches!(**t, Int | Real | Text) => (**t).clone(),
        ("max" | "min", [t @ (Int | Real | Text), rest @ ..])
            if !rest.is_empty() && rest.iter().all(|x| x == t) =>
        {
            t.clone()
        }
        ("values", [Dict(t)]) => t.clone().list(),
        ("split" | "args" | "keys", _) => Text.list(),
        ("vadd", _) => Real.list(),
        ("codes" | "to_bytes" | "read_bytes", _) => Int.list(),
        ("csv_decode", _) => Any.list().list(),
        (
            "print" | "assert" | "assert_eq" | "seed" | "write_text" | "write_bytes"
            | "overwrite_bytes" | "set_workers" | "set_device",
            _,
        ) => Unit,
        ("len" | "parse_int" | "parse_hex" | "workers" | "cpu_count" | "int" | "round", _) => Int,
        (
            "parse_float" | "clock_ms" | "random" | "pow" | "dot" | "f64" | "sqrt" | "sin" | "cos"
            | "exp" | "log" | "abs",
            _,
        ) => Real,
        ("sum", [List(_)]) => Real,
        ("contains" | "starts_with" | "ends_with" | "has" | "is_na", _) => Bool,
        (
            "read_text" | "trim" | "upper" | "lower" | "str" | "json_encode" | "join"
            | "csv_encode" | "replace" | "fixed" | "input" | "device" | "last_backend"
            | "await_text" | "hex" | "from_codes" | "from_bytes",
            _,
        ) => Text,
        _ => Any,
    }
}
/// All nodes right inside of another one, with `iter` or `iter_mut`.
macro_rules! inside {
    ($kind:expr, $iter:ident, $first:path) => {
        match $kind {
            Kind::Const(_) | Kind::Var(_) | Kind::Given(_) | Kind::Random => vec![],
            Kind::Calc(_, p)
            | Kind::Compare(_, p)
            | Kind::Same(_, p)
            | Kind::And(p)
            | Kind::Or(p)
            | Kind::Element(p)
            | Kind::Letter(p)
            | Kind::Has(p)
            | Kind::Lookup(p, _)
            | Kind::Power(p)
            | Kind::Bits(_, p)
            | Kind::AnyCalc(_, p)
            | Kind::AnyTest(_, p)
            | Kind::AnyIndex(p)
            | Kind::AnyField(p) => p.$iter().collect(),
            Kind::Float(x)
            | Kind::Not(x)
            | Kind::Length(x)
            | Kind::IsMissing(x)
            | Kind::Field(x, _)
            | Kind::Math(_, x)
            | Kind::Whole(x, _)
            | Kind::Checked(_, x)
            | Kind::Attempt(x)
            | Kind::Take(x)
            | Kind::Column(_, x, _) => vec![x],
            Kind::Join(v)
            | Kind::Make(_, v, _)
            | Kind::List(v)
            | Kind::Call(_, v, _)
            | Kind::Outside(_, v)
            | Kind::Interpret(_, v)
            | Kind::Dead(v) => v.$iter().collect(),
            Kind::Dict(v) => v.$iter().map(|(_, x)| x).collect(),
            Kind::Changed(_, x, v) => std::iter::once($first(x)).chain(v).collect(),
            Kind::Caller(_, v, x) => v.$iter().chain(std::iter::once($first(x))).collect(),
        }
    };
}
impl Node {
    /// All nodes right inside of this one.
    pub fn children(&self) -> Vec<&Node> {
        inside!(&self.kind, iter, Box::as_ref)
    }
    pub fn children_mut(&mut self) -> Vec<&mut Node> {
        inside!(&mut self.kind, iter_mut, Box::as_mut)
    }
    /// What must be there first.
    pub fn parts(&self) -> Vec<&Node> {
        match &self.kind {
            // The right side may never be needed.
            Kind::And(p) | Kind::Or(p) => vec![&p[0]],
            // It may fail, and the rest still goes on.
            Kind::Attempt(_) => vec![],
            Kind::Caller(_, v, _) => v.iter().collect(),
            _ => self.children(),
        }
    }
}
/// The nodes of a statement, or its blocks.
macro_rules! nodes {
    ($act:expr, $iter:ident) => {
        match $act {
            Act::Let(_, x)
            | Act::Assign(_, x)
            | Act::AssignAny(_, x)
            | Act::Push(_, x)
            | Act::If(x, ..)
            | Act::While(x, _)
            | Act::Return(x)
            | Act::Eval(x) => vec![x],
            Act::SetAt(_, a, b)
            | Act::Put(_, a, b)
            | Act::For(_, a, b, _)
            | Act::Each(_, a, b, _) => vec![a, b],
            Act::Append(_, v) | Act::Update(_, _, v) => v.$iter().collect(),
            Act::Rows(_, path, _) => path.$iter().collect(),
            Act::Break | Act::Continue => vec![],
        }
    };
}
macro_rules! blocks {
    ($act:expr) => {
        match $act {
            Act::If(_, a, b) => vec![a, b],
            Act::While(_, b)
            | Act::For(_, _, _, b)
            | Act::Each(_, _, _, b)
            | Act::Rows(_, _, b) => vec![b],
            _ => vec![],
        }
    };
}
impl Act {
    pub fn nodes(&self) -> Vec<&Node> {
        nodes!(self, iter)
    }
    pub fn nodes_mut(&mut self) -> Vec<&mut Node> {
        nodes!(self, iter_mut)
    }
    pub fn blocks(&self) -> Vec<&Vec<Step>> {
        blocks!(self)
    }
    pub fn blocks_mut(&mut self) -> Vec<&mut Vec<Step>> {
        blocks!(self)
    }
}
