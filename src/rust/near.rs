// Elements of arrays at hand, in native programs.
//
// A `View` of `typed_values.rs` says where the elements of an array are. Code has one for the
// array of each variable that it uses often, and a loop has one for each array inside of
// something else that it needs in every round, like `g[y]` in a loop over `x`. What has to
// happen for them is the same as in machine code: see `emit/views.rs` and `emit/rows.rs`.
use super::*;
use crate::{
    moves::{mentions, same},
    uses::{Inside, Uses, needed, needed_by, news, root},
};

/// Whether the elements of a variable are at hand.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum At {
    /// Code looks at the array each time.
    No,
    /// To read them. The variable never gets another array.
    Seen,
    /// Also to change them.
    Mine,
}
/// An array inside of something else, which stays where it is as long as a loop runs.
pub(super) struct Row {
    place: Node,
    /// Its view is `r1` and so on.
    name: usize,
    /// Whether it is good for changes too.
    changes: bool,
}
/// More of them would not fit into registers.
const ROWS: usize = 8;

fn is_number(ty: &Ty) -> bool {
    matches!(ty, Ty::Int | Ty::Real | Ty::Bool)
}
/// Whether finding the value never fails.
fn is_sure(x: &Node) -> bool {
    match &x.kind {
        Kind::Const(_) | Kind::Var(_) | Kind::Given(_) => true,
        Kind::Calc(Op::Add | Op::Sub | Op::Mul, p) => x.ty == Ty::Real && p.iter().all(is_sure),
        Kind::Float(x) | Kind::Math(_, x) | Kind::Not(x) => is_sure(x),
        Kind::Compare(_, p) | Kind::And(p) | Kind::Or(p) => p.iter().all(is_sure),
        _ => false,
    }
}

impl Writer<'_> {
    /// Which variables of a unit have a view: those that it uses more often than they get
    /// another array.
    pub(super) fn viewed(&self, u: usize) -> Vec<At> {
        let unit = &self.units[u].unit;
        let all = uses::uses(unit, &self.keeps, |_| None);
        let view = |(v, (var, uses)): (usize, (&Var, Uses))| {
            let often = uses.reads + uses.changes + uses.pushes > uses.news;
            if !matches!(var.ty, Ty::List(_)) || !is_number(inner(&var.ty)) || !often {
                At::No
            } else if unit.takes.get(v) == Some(&false) {
                At::Seen
            } else {
                At::Mine
            }
        };
        unit.vars.iter().zip(all).enumerate().map(view).collect()
    }
    /// Makes the view of a variable that just got its first array.
    pub(super) fn view(&mut self, v: usize) {
        if self.views[v] == At::No {
            return;
        }
        let ty = self.rust(inner(&self.vars[v].ty));
        match self.views[v] {
            At::Mine => put!(self, "let mut w{v}=t::View::<{ty}>::of(&mut v{v});"),
            _ => put!(self, "let w{v}=t::View::<{ty}>::seen(&v{v});"),
        }
    }
    /// The variable, if it has a view.
    pub(super) fn has_view(&self, x: &Node) -> Option<usize> {
        match x.kind {
            Kind::Var(v) if self.views[v] != At::No => Some(v),
            _ => None,
        }
    }
    /// Code that looks at the array which the variable has now.
    pub(super) fn again(&self, v: usize) -> String {
        match self.views[v] {
            At::Mine => format!("w{v}=t::View::of(&mut v{v});"),
            _ => String::new(),
        }
    }
    /// Somebody gets a value that is in a variable, and may keep it.
    pub(super) fn lend_all(&mut self, x: &Node) {
        if let Kind::Var(v) = x.kind
            && self.views[v] == At::Mine
        {
            put!(self, "w{v}.lend();")
        }
        if !has_no_part(&x.ty) {
            self.lend_parts(x)
        }
    }
    /// The same for somebody who may only keep something inside of the value.
    pub(super) fn lend_parts(&mut self, x: &Node) {
        let Some(v) = root(x) else { return };
        for row in &self.rows {
            if row.changes && root(&row.place) == Some(v) {
                put!(self, "r{}.lend();", row.name)
            }
        }
    }

    /// Code for an Int that never fails. If there is none it leaves the code around it.
    fn quiet(&self, x: &Node) -> Option<String> {
        if x.ty != Ty::Int {
            return None;
        }
        Some(match &x.kind {
            Kind::Const(Value::Int(i)) => format!("({i}i64)"),
            Kind::Var(v) => format!("v{v}"),
            Kind::Length(a) if let (Kind::Var(v), Ty::List(_)) = (&a.kind, &a.ty) => {
                format!("(v{v}.len() as i64)")
            }
            Kind::Calc(op, p) => {
                let (a, b) = (self.quiet(&p[0])?, self.quiet(&p[1])?);
                format!("i64::checked_{}({a},{b})?", named(*op))
            }
            _ => return None,
        })
    }
    /// The same for an array or a struct in a place, which is only looked at.
    fn quiet_place(&self, x: &Node) -> Option<String> {
        let part = match &x.kind {
            Kind::Var(v) => return Some(format!("&v{v}")),
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else { return None };
                let place = self.types.records[id].schema.places[*i];
                format!("t::part({},{place})", self.quiet_place(a)?)
            }
            Kind::Element(p) if matches!(p[0].ty, Ty::List(_)) => {
                let (list, i) = (self.quiet_place(&p[0])?, self.quiet(&p[1])?);
                format!("t::if_there({list},{i})?")
            }
            _ => return None,
        };
        matches!(x.ty, Ty::List(_) | Ty::Struct(_))
            .then(|| format!("t::if_{}({part})?", word(&x.ty)))
    }
    /// Code that looks at an array inside of something else.
    fn peek(&self, x: &Node, changes: bool) -> Option<String> {
        let ty = self.rust(inner(&x.ty));
        if !changes {
            let place = self.quiet_place(x)?;
            return Some(format!("t::View::<{ty}>::row((||Some({place}))())"));
        }
        let Kind::Element(p) = &x.kind else {
            return None;
        };
        let (Kind::Var(v), i) = (&p[0].kind, self.quiet(&p[1])?) else {
            return None;
        };
        Some(format!(
            "{{let i=(||Some({i}))();t::View::<{ty}>::row_mut(&mut v{v},i)}}"
        ))
    }
    fn row(&self, x: &Node, changes: bool) -> Option<usize> {
        let mut all = self.rows.iter().rev();
        let row = all.find(|row| (row.changes || !changes) && same(x, &row.place))?;
        Some(row.name)
    }
    /// Before the first round of a loop: looks at the arrays that it needs in all of them.
    /// `v` is new in each round. Gives how many there were before.
    pub(super) fn look_ahead(
        &mut self,
        v: Option<usize>,
        condition: Option<&Node>,
        b: &[Step],
    ) -> usize {
        let before = self.rows.len();
        let mut all = vec![];
        if let Some(x) = condition {
            needed_by(x, &mut all)
        }
        needed(b, &mut all);
        // One that changes comes first, because its view is good for all.
        all.sort_by_key(|(_, changes)| !changes);
        let mut moved: Vec<_> = v.into_iter().collect();
        news(b, &mut moved);
        for (x, changes) in all {
            if self.rows.len() < ROWS
                && is_number(inner(&x.ty))
                && self.row(x, changes).is_none()
                && !moved.iter().any(|v| mentions(x, *v))
                && let Some(code) = self.peek(x, changes)
            {
                self.last += 1;
                let name = self.last;
                put!(self, "let mut r{name}={code};");
                self.rows.push(Row {
                    place: x.clone(),
                    name,
                    changes,
                })
            }
        }
        before
    }
    /// A build for tests looks at the array once more each time when its view is used.
    fn row_agrees(&mut self, name: usize) {
        if !cfg!(debug_assertions) {
            return;
        }
        let row = self.rows.iter().find(|row| row.name == name);
        let code = row.and_then(|row| self.peek(&row.place, row.changes));
        if let Some(code) = code {
            put!(self, "debug_assert!(r{name}.is_like({code}));")
        }
    }
    /// An error about the array comes before those of what is found after it.
    fn array_first(&mut self, row: usize, list: &Node, later: &[&Node]) {
        if !later.iter().all(|x| is_sure(x)) {
            put!(self, "if r{row}.is_none(){{");
            self.find(list, &mut None);
            put!(self, "}}")
        }
    }
    /// The number of an element in an array inside of something else.
    fn number_after(&mut self, row: usize, list: &Node, i: &Node) -> String {
        let Kind::Calc(op @ (Op::Add | Op::Sub | Op::Mul), p) = &i.kind else {
            self.array_first(row, list, &[i]);
            let i = self.number(i);
            return self.once(i);
        };
        if !p.iter().all(is_sure) {
            self.array_first(row, list, &[i]);
            let i = self.number(i);
            return self.once(i);
        }
        // Only when it does not fit somebody has to look at the array.
        let (a, b) = (self.number(&p[0]), self.number(&p[1]));
        let name = self.new_name();
        let f = named(*op);
        put!(
            self,
            "let {name}=match t::{f}({a},{b}){{Ok(x)=>x,Err(e)=>{{"
        );
        self.find(list, &mut None);
        put!(self, "return Err(e)}}}};");
        name
    }
    /// An element of an array inside of something else. None: the array is not at hand.
    pub(super) fn element_inside(&mut self, p: &[Node; 2]) -> Option<Got> {
        let (list, i) = (&p[0], &p[1]);
        let row = self.row(list, false)?;
        if root(list).is_none_or(|v| takes(i, v)) {
            return None;
        }
        let i = self.number_after(row, list, i);
        self.row_agrees(row);
        let name = self.new_name();
        put!(
            self,
            "let {name}=match r{row}.near({i}){{Some(x)=>x,None=>{{"
        );
        let got = self.find(list, &mut None);
        put!(self, "t::far(&{},{i})?}}}};", got.code());
        Some(Got::Number(name))
    }
    /// Changes a number inside of the array at `i` in the array of a variable. False: they are
    /// no numbers.
    pub(super) fn set_inside(&mut self, v: usize, i: &Node, new: Inside) -> bool {
        let Inside { list, at, x } = new;
        let elem = inner(&list.ty);
        if !is_number(elem) || takes(i, v) || takes(at, v) || takes(x, v) {
            return false;
        }
        put!(self, "{{");
        let i = self.number(i);
        let i = self.once(i);
        let row = self.row(list, true);
        match row {
            Some(row) => self.array_first(row, list, &[at, x]),
            None if is_sure(at) && is_sure(x) => {}
            None => _ = self.find(list, &mut None),
        }
        let at = self.number(at);
        let at = self.once(at);
        let x = self.kept(x, elem);
        let x = self.once(x);
        let done = match row {
            Some(row) => {
                self.row_agrees(row);
                format!("r{row}.put({at},{x})")
            }
            None => format!("t::put_inside(&mut v{v},{i},{at},{x})"),
        };
        put!(self, "if !{done}{{t::set_inside(&mut v{v},{i},{at},{x})?;");
        // There may be copies now.
        let all = self.rows.iter().filter(|row| root(&row.place) == Some(v));
        let all = all.map(|row| (row.name, self.peek(&row.place, row.changes)));
        for (name, code) in all.collect::<Vec<_>>() {
            let code = code.expect("it was there before the loop");
            put!(self, "r{name}={code};")
        }
        put!(self, "}}}}\n");
        true
    }
}
