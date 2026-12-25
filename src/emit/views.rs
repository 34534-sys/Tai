// Arrays in registers.
//
// Before code can use an element it needs to know how the array stores its elements, how many
// there are and where they are, and before a change also whether somebody else has the array
// too. All of that is in memory, and mostly the same in every round of a loop. For a variable
// that is used often the code therefore keeps a view of its array: the address of the
// elements, and how many of them can be read, changed and added right there.
//
// A view with zeros is always good, because all others look at the array itself. So whoever
// may give the array one owner more puts zeros there, and whoever may put another array in
// its place looks at that one. Reading stays good all the time: nobody changes an array that
// has several owners.
use super::*;
use crate::uses::ROUNDS;

/// The registers for the array of a variable.
#[derive(Clone, Copy)]
pub(super) struct View {
    /// The address of the elements.
    data: Variable,
    /// How many elements can be read there. Zero when the array does not store them as arrays
    /// of this type mostly do.
    seen: Variable,
    /// How many can be changed there. Zero also when somebody else may have the array.
    mine: Option<Variable>,
    /// For how many there is room, and zero in the same cases.
    room: Option<Variable>,
    /// Whether to look at the array again before a function outside changes it, because others
    /// only have it for a while.
    again: bool,
}
impl View {
    /// For somebody who does not change the array.
    pub(super) fn only_seen(self) -> Self {
        Self {
            mine: None,
            room: None,
            again: false,
            ..self
        }
    }
}
/// What memory says about an array.
pub(super) struct Elements {
    pub(super) how: V,
    pub(super) len: V,
    pub(super) data: V,
    /// How many can be read right from memory.
    pub(super) seen: V,
}
impl Emit<'_, '_, '_> {
    /// Makes a view for a variable that just got its first array, if that is worth it.
    pub(super) fn view(&mut self, v: usize) {
        let uses = self.uses[v];
        let good = match &self.unit.vars[v].ty {
            Ty::List(elem) => !matches!(**elem, Ty::Any | Ty::Never),
            _ => false,
        };
        if !good || uses.reads + uses.changes + uses.pushes <= uses.news {
            return;
        }
        let mut often = |times: u64| {
            let often = times > 2 * uses.news;
            often.then(|| self.b.declare_var(I64))
        };
        let (mine, room) = (often(uses.changes), often(uses.pushes));
        self.views[v] = Some(View {
            data: self.b.declare_var(I64),
            seen: self.b.declare_var(I64),
            mine,
            room,
            again: uses.lent >= ROUNDS,
        });
        self.refresh(v)
    }
    /// Looks at the array that the variable has now.
    pub(super) fn refresh(&mut self, v: usize) {
        let Some(view) = self.views[v] else { return };
        let elem = inner(&self.unit.vars[v].ty);
        let list = self.array(v);
        let p = self.word(list);
        let all = self.elements(p, elem);
        self.b.def_var(view.data, all.data);
        self.b.def_var(view.seen, all.seen);
        if view.mine.is_none() && view.room.is_none() {
            return;
        }
        let zero = self.int(0);
        let owners = self.b.ins().load(I64, FLAGS, p, 0);
        let alone = self.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
        let good = self.if_plain(alone, all.how, elem);
        if let Some(mine) = view.mine {
            let count = self.b.ins().select(good, all.len, zero);
            self.b.def_var(mine, count)
        }
        if let Some(room) = view.room {
            let count = self.b.ins().load(I64, FLAGS, p, self.shared.layout.room);
            let count = self.b.ins().select(good, count, zero);
            self.b.def_var(room, count)
        }
    }
    /// Looks at the array in this block.
    pub(super) fn elements(&mut self, p: V, elem: &Ty) -> Elements {
        let at = self.shared.layout;
        let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
        let len = self.b.ins().load(I64, FLAGS, p, at.len);
        let data = self.b.ins().load(I64, FLAGS, p, at.data);
        let zero = self.int(0);
        let plain = self.readable(how, elem);
        let seen = self.b.ins().select(plain, len, zero);
        Elements {
            how,
            len,
            data,
            seen,
        }
    }
    /// The same after a function outside changed the array, if a variable has it.
    pub(super) fn look_again(&mut self, v: Option<usize>) {
        if let Some(v) = v {
            self.refresh(v)
        }
    }
    /// The array in a variable, for somebody who does not keep it.
    pub(super) fn array(&mut self, v: usize) -> Spot {
        match self.homes[v] {
            Home::Value(s) => s,
            Home::Lent(r) => Spot::At(self.b.use_var(r), 0),
            _ => unreachable!("{:?} is in no cell", self.unit.vars[v]),
        }
    }
    /// Somebody gets the array of a variable and may keep it.
    pub(super) fn lend(&mut self, v: usize) {
        let Some(View { mine, room, .. }) = self.views[v] else {
            return;
        };
        for count in [mine, room].into_iter().flatten() {
            let zero = self.int(0);
            self.b.def_var(count, zero)
        }
    }
    /// The array of a variable goes away, and an empty one takes its place.
    pub(super) fn lose(&mut self, v: usize) {
        self.lend(v);
        if let Some(view) = self.views[v] {
            let zero = self.int(0);
            self.b.def_var(view.seen, zero)
        }
    }
    /// Tests look whether a view is right each time when it is used.
    #[cfg(test)]
    fn agrees(&mut self, v: usize) {
        let Some(view) = self.views[v] else { return };
        let list = self.array(v);
        let mut args = vec![self.address(list)];
        for x in [Some(view.data), Some(view.seen), view.mine, view.room] {
            args.push(match x {
                Some(x) => self.b.use_var(x),
                None => self.int(0),
            })
        }
        self.outside(support::agrees as *const (), &args, None);
    }
    #[cfg(not(test))]
    fn agrees(&mut self, _: usize) {}

    /// The address of the elements of a variable, and how many can be read there. None: the
    /// variable has no view.
    pub(super) fn elements_seen(&mut self, v: usize) -> Option<[V; 2]> {
        let view = self.views[v]?;
        self.agrees(v);
        Some([view.data, view.seen].map(|x| self.b.use_var(x)))
    }
    /// An element of the array of a variable, and whether it is there and not a copy.
    pub(super) fn element_seen(&mut self, v: usize, i: V, ty: &Ty) -> Option<(Got, V)> {
        let [data, seen] = self.elements_seen(v)?;
        let good = self.b.ins().icmp(IntCC::UnsignedLessThan, i, seen);
        let list = self.array(v);
        let slow = |e: &mut Self, out| e.element_outside(list, i, out);
        Some((self.element_of(good, data, i, ty, slow), good))
    }
    /// Goes to the first block, with the address of the elements, if element `i` can be
    /// changed there, and otherwise to the second one. None: the view does not say.
    pub(super) fn change_seen(
        &mut self,
        v: Option<usize>,
        i: V,
        fast: Block,
        slow: Block,
    ) -> Option<V> {
        let v = v?;
        let view = self.views[v]?;
        let mine = view.mine?;
        self.agrees(v);
        let test = |e: &mut Self, other: Block| {
            let mine = e.b.use_var(mine);
            let good = e.b.ins().icmp(IntCC::UnsignedLessThan, i, mine);
            e.b.ins().brif(good, fast, &[], other, &[]);
        };
        if view.again {
            let again = self.cold();
            test(self, again);
            self.enter(again);
            self.refresh(v)
        }
        test(self, slow);
        self.enter(fast);
        Some(self.b.use_var(view.data))
    }
    /// The same for a new element. Gives the address of the elements, and how many there are.
    pub(super) fn push_seen(
        &mut self,
        v: Option<usize>,
        fast: Block,
        slow: Block,
    ) -> Option<[V; 2]> {
        let v = v?;
        let view = self.views[v]?;
        let room = view.room?;
        self.agrees(v);
        let test = |e: &mut Self, other: Block| {
            let (seen, room) = (e.b.use_var(view.seen), e.b.use_var(room));
            let good = e.b.ins().icmp(IntCC::UnsignedLessThan, seen, room);
            e.b.ins().brif(good, fast, &[], other, &[]);
        };
        if view.again {
            let again = self.cold();
            test(self, again);
            self.enter(again);
            self.refresh(v)
        }
        test(self, slow);
        self.enter(fast);
        Some([self.b.use_var(view.data), self.b.use_var(view.seen)])
    }
    /// The array of a variable, which has no other owner, got longer in its place.
    pub(super) fn longer(&mut self, v: Option<usize>, len: V) {
        if let Some(view) = v.and_then(|v| self.views[v]) {
            self.b.def_var(view.seen, len);
            if let Some(mine) = view.mine {
                self.b.def_var(mine, len)
            }
        }
    }
}
