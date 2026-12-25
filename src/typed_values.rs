// The other part of the module `t`, for programs with arrays, Dicts, structs or values whose
// types are only known when they run.
values! {
    Array as_list to_list lend_list Rc<Buffer>;
    Dict as_dict to_dict lend_dict Rc<Fields>;
    Struct as_record to_record lend_record Struct;
}
needed! {
    Array "Array" need_list Rc<Buffer>;
    Dict "Dict" need_dict Rc<Fields>;
}
#[inline(always)]
pub fn lend_any(x: &Value) -> Lent<'_> {
    // SAFETY: nobody ends the copy, and the value stays where it is meanwhile.
    Lent::new(unsafe { std::ptr::read(x) })
}

// Arrays. They may store their values in any way, whatever their type is.
/// A new value in an array that has other owners, or stores its values in another way.
#[cold]
#[inline(never)]
fn write(l: &mut Rc<Buffer>, i: Option<usize>, x: Value) {
    Buffer::write(l, i, &x)
}
macro_rules! arrays {
    ($($kind:ident $value:ident $get:ident $at:ident $all:ident $push:ident $set:ident $inner:ty;)*) => {$(
        #[inline(always)]
        pub fn $at(l: &Buffer, i: i64) -> Q<$inner> {
            #[cold]
            #[inline(never)]
            fn other(l: &Buffer, i: i64) -> Q<$inner> {
                match l.get(i as usize) {
                    Some(x) => Ok($get(&x)),
                    None => Err(bounds()),
                }
            }
            if let Buffer::$kind(v) = l
                && let Some(x) = v.get(i as usize)
            {
                return Ok(*x);
            }
            other(l, i)
        }
        /// All of them, to go through.
        pub fn $all(l: &Buffer) -> std::borrow::Cow<'_, [$inner]> {
            match l {
                Buffer::$kind(v) => v.into(),
                l => l.iter().map(|x| $get(&x)).collect(),
            }
        }
        #[inline(always)]
        pub fn $push(l: &mut Rc<Buffer>, x: $inner) {
            if let Some(Buffer::$kind(v)) = Rc::get_mut(l) {
                v.push(x)
            } else {
                write(l, None, Value::$value(x))
            }
        }
        #[inline(always)]
        pub fn $set(l: &mut Rc<Buffer>, i: i64, x: $inner) -> Q<()> {
            if let Some(Buffer::$kind(v)) = Rc::get_mut(l)
                && let Some(old) = v.get_mut(i as usize)
            {
                *old = x;
                return Ok(());
            }
            if i as usize >= l.len() {
                return Err(bounds());
            }
            write(l, Some(i as usize), Value::$value(x));
            Ok(())
        }
        impl Number for $inner {
            #[inline(always)]
            fn all(l: &Buffer) -> Option<&Vec<Self>> {
                match l {
                    Buffer::$kind(v) => Some(v),
                    _ => None,
                }
            }
            #[inline(always)]
            fn all_mut(l: &mut Buffer) -> Option<&mut Vec<Self>> {
                match l {
                    Buffer::$kind(v) => Some(v),
                    _ => None,
                }
            }
            fn at(l: &Buffer, i: i64) -> Q<Self> {
                $at(l, i)
            }
            fn set(l: &mut Rc<Buffer>, i: i64, x: Self) -> Q<()> {
                $set(l, i, x)
            }
            fn push(l: &mut Rc<Buffer>, x: Self) {
                $push(l, x)
            }
        }
    )*};
}
/// Numbers that arrays have one after another, and what to do for each kind of them.
pub trait Number: Copy {
    fn all(l: &Buffer) -> Option<&Vec<Self>>;
    fn all_mut(l: &mut Buffer) -> Option<&mut Vec<Self>>;
    fn at(l: &Buffer, i: i64) -> Q<Self>;
    fn set(l: &mut Rc<Buffer>, i: i64, x: Self) -> Q<()>;
    fn push(l: &mut Rc<Buffer>, x: Self);
}
/// Where the elements of the array in a variable are, and how many of them can be read,
/// changed and added there. Code that uses a variable often has them at hand this way, and
/// need not look into the array each time.
///
/// Zeros are always right, because then the code looks at the array itself. So whoever may
/// give the array one owner more puts zeros there, and whoever may put another array in its
/// place looks at that one. Reading stays good all the time: nobody changes an array that has
/// several owners.
pub struct View<T> {
    data: *mut T,
    seen: usize,
    mine: usize,
    room: usize,
}
impl<T: Number> View<T> {
    const NONE: Self = Self {
        data: std::ptr::null_mut(),
        seen: 0,
        mine: 0,
        room: 0,
    };
    /// For somebody who does not change the array.
    #[inline(always)]
    pub fn seen(l: &Buffer) -> Self {
        match T::all(l) {
            Some(v) => Self {
                data: v.as_ptr().cast_mut(),
                seen: v.len(),
                ..Self::NONE
            },
            None => Self::NONE,
        }
    }
    #[inline(always)]
    pub fn of(l: &mut Rc<Buffer>) -> Self {
        match Rc::get_mut(l).and_then(T::all_mut) {
            Some(v) => Self {
                data: v.as_mut_ptr(),
                seen: v.len(),
                mine: v.len(),
                room: v.capacity(),
            },
            None => Self::seen(l),
        }
    }
    /// Somebody gets the array and may keep it.
    #[inline(always)]
    pub fn lend(&mut self) {
        (self.mine, self.room) = (0, 0)
    }
    #[inline(always)]
    fn agrees(&self, l: &Rc<Buffer>) {
        debug_assert!([self.seen, self.mine, self.room] == [0; 3] || {
            let v = T::all(l).expect("a view of numbers");
            let alone = Rc::strong_count(l) == 1;
            (self.data.cast_const(), self.seen) == (v.as_ptr(), v.len())
                && (self.mine == 0 || alone && self.mine == v.len())
                && (self.room == 0 || alone && self.room == v.capacity())
        })
    }
    #[inline(always)]
    pub fn len(&self, l: &Rc<Buffer>) -> i64 {
        self.agrees(l);
        (if self.seen == 0 { l.len() } else { self.seen }) as i64
    }
    #[inline(always)]
    pub fn at(&self, l: &Rc<Buffer>, i: i64) -> Q<T> {
        #[cold]
        #[inline(never)]
        fn other<T: Number>(l: &Rc<Buffer>, i: i64) -> Q<T> {
            T::at(l, i)
        }
        self.agrees(l);
        if (i as usize) < self.seen {
            // SAFETY: so many elements are there, as long as the variable has this array.
            return Ok(unsafe { *self.data.add(i as usize) });
        }
        other(l, i)
    }
    #[inline(always)]
    pub fn set(&mut self, l: &mut Rc<Buffer>, i: i64, x: T) -> Q<()> {
        #[cold]
        #[inline(never)]
        fn other<T: Number>(l: &mut Rc<Buffer>, i: i64, x: T) -> Q<View<T>> {
            T::set(l, i, x)?;
            Ok(View::of(l))
        }
        self.agrees(l);
        if (i as usize) < self.mine {
            // SAFETY: the same, and nobody else has it.
            unsafe { *self.data.add(i as usize) = x };
            return Ok(());
        }
        *self = other(l, i, x)?;
        Ok(())
    }
    #[inline(always)]
    pub fn push(&mut self, l: &mut Rc<Buffer>, x: T) {
        #[cold]
        #[inline(never)]
        fn other<T: Number>(l: &mut Rc<Buffer>, x: T) -> View<T> {
            T::push(l, x);
            View::of(l)
        }
        self.agrees(l);
        if self.seen < self.room {
            // SAFETY: nobody else has the array of these numbers, and it has room.
            unsafe {
                self.data.add(self.seen).write(x);
                self.seen += 1;
                self.mine = self.seen;
                let all = Rc::get_mut(l).and_then(T::all_mut).unwrap_unchecked();
                all.set_len(self.seen)
            }
            return;
        }
        *self = other(l, x)
    }

    /// Of an array inside of something else, if it is there.
    #[inline(always)]
    pub fn row(l: Option<&Rc<Buffer>>) -> Self {
        match l {
            Some(l) => Self::seen(l),
            None => Self::NONE,
        }
    }
    /// The same for somebody who changes the array at `i`. Nobody else may have the one around
    /// it either.
    #[inline(always)]
    pub fn row_mut(l: &mut Rc<Buffer>, i: Option<i64>) -> Self {
        let Some(i) = i else {
            return Self::NONE;
        };
        match inside(l, i) {
            Some(l) => Self::of(l),
            None => Self::row(if_there(l, i).and_then(if_list)),
        }
    }
    #[inline(always)]
    pub fn is_none(&self) -> bool {
        self.seen == 0
    }
    pub fn is_like(&self, now: Self) -> bool {
        (self.data, self.seen) == (now.data, now.seen) && [0, now.mine].contains(&self.mine)
    }
    #[inline(always)]
    pub fn near(&self, i: i64) -> Option<T> {
        // SAFETY: so many elements are there, as long as the array stays where it is.
        ((i as usize) < self.seen).then(|| unsafe { *self.data.add(i as usize) })
    }
    /// Changes an element. False: this has to happen another way.
    #[inline(always)]
    pub fn put(&mut self, i: i64, x: T) -> bool {
        let there = (i as usize) < self.mine;
        if there {
            // SAFETY: the same, and nobody else has it.
            unsafe { *self.data.add(i as usize) = x }
        }
        there
    }
}
#[cold]
#[inline(never)]
pub fn far<T: Number>(l: &Rc<Buffer>, i: i64) -> Q<T> {
    T::at(l, i)
}
#[inline(always)]
pub fn if_there(l: &Buffer, i: i64) -> Option<&Value> {
    match l {
        Buffer::Mixed(v) => v.get(i as usize),
        _ => None,
    }
}
#[inline(always)]
pub fn if_list(x: &Value) -> Option<&Rc<Buffer>> {
    match x {
        Value::Array(l) => Some(l),
        _ => None,
    }
}
#[inline(always)]
pub fn if_record(x: &Value) -> Option<&Struct> {
    match x {
        Value::Struct(s) => Some(s),
        _ => None,
    }
}
/// The array at a place in another one that nobody else has.
#[inline(always)]
fn inside(l: &mut Rc<Buffer>, i: i64) -> Option<&mut Rc<Buffer>> {
    let Some(Buffer::Mixed(v)) = Rc::get_mut(l) else {
        return None;
    };
    match v.get_mut(i as usize) {
        Some(Value::Array(l)) => Some(l),
        _ => None,
    }
}
/// Changes element `at` of the array at `i`. False: this has to happen another way.
#[inline(always)]
pub fn put_inside<T: Number>(l: &mut Rc<Buffer>, i: i64, at: i64, x: T) -> bool {
    let all = inside(l, i).and_then(Rc::get_mut).and_then(T::all_mut);
    let old = all.and_then(|v| v.get_mut(at as usize));
    old.map(|old| *old = x).is_some()
}
#[cold]
#[inline(never)]
pub fn set_inside<T: Number>(l: &mut Rc<Buffer>, i: i64, at: i64, x: T) -> Q<()> {
    let mut row = to_list(Spot::in_list(l, i)?.take());
    let done = T::set(&mut row, at, x);
    set(l, i, Value::Array(row))?;
    done
}
arrays! {
    Int Int int int_at ints push_int set_int i64;
    Real F64 real real_at reals push_real set_real f64;
    Bool Bool bool bool_at bools push_bool set_bool bool;
}
/// An element that is no number.
#[inline(always)]
pub fn value_at(l: &Buffer, i: i64) -> Q<&Value> {
    match l {
        Buffer::Mixed(v) => v.get(i as usize).ok_or_else(bounds),
        _ => Err(bounds()),
    }
}
#[inline(always)]
pub fn text_at(l: &Buffer, i: i64) -> Q<&Str> {
    let i = i as usize;
    match l {
        Buffer::Mixed(v) => v.get(i).map(as_text),
        Buffer::Categories(ids, names) | Buffer::MaybeCategories(ids, names) => {
            ids.get(i).map(|id| &names[usize::from(*id)])
        }
        _ => None,
    }
    .ok_or_else(bounds)
}
/// An element of any type. It goes to `place` when the array has no such value itself.
#[inline(always)]
pub fn any_at<'a>(l: &'a Buffer, i: i64, place: &'a mut Value) -> Q<&'a Value> {
    let i = i as usize;
    *place = match l {
        Buffer::Mixed(v) => return v.get(i).ok_or_else(bounds),
        Buffer::Int(v) => v.get(i).map(|x| Value::Int(*x)),
        Buffer::Real(v) => v.get(i).map(|x| Value::F64(*x)),
        l => l.get(i),
    }
    .ok_or_else(bounds)?;
    Ok(place)
}
pub fn push(l: &mut Rc<Buffer>, x: Value) {
    match (Rc::get_mut(l), &x) {
        (Some(Buffer::Mixed(v)), _) if !v.is_empty() => v.push(x),
        (Some(Buffer::Int(v)), Value::Int(x)) => v.push(*x),
        (Some(Buffer::Real(v)), Value::F64(x)) => v.push(*x),
        _ => write(l, None, x),
    }
}
pub fn set(l: &mut Rc<Buffer>, i: i64, x: Value) -> Q<()> {
    let i = i as usize;
    if i >= l.len() {
        return Err(bounds());
    }
    match (Rc::get_mut(l), &x) {
        (Some(Buffer::Mixed(v)), _) => v[i] = x,
        (Some(Buffer::Int(v)), Value::Int(x)) => v[i] = *x,
        (Some(Buffer::Real(v)), Value::F64(x)) => v[i] = *x,
        _ => write(l, Some(i), x),
    }
    Ok(())
}

// Dicts and structs.
/// A place of the program that asks for a name, and where that was the last time. Records
/// mostly have the same names, so it is there again.
pub struct Site(std::sync::atomic::AtomicUsize);
impl Site {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(std::sync::atomic::AtomicUsize::new(0))
    }
    #[inline(always)]
    fn last(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn position(&self, d: &Fields, name: &str) -> Option<usize> {
        let at = d.position(name)?;
        self.0.store(at, std::sync::atomic::Ordering::Relaxed);
        Some(at)
    }
}
/// The value of a name that is part of the program.
#[inline(always)]
pub fn known<'a>(d: &'a Fields, name: &str, site: &Site) -> Option<&'a Value> {
    #[inline(never)]
    fn other<'a>(d: &'a Fields, name: &str, site: &Site) -> Option<&'a Value> {
        site.position(d, name).map(|i| &d.unordered()[i].1)
    }
    if let Fields::Few(_, all) = d
        && let Some((k, x)) = all.get(site.last())
        && short::same(k.as_bytes(), name.as_bytes())
    {
        return Some(x);
    }
    other(d, name, site)
}
#[cold]
#[inline(never)]
fn missing(name: &str, as_field: bool) -> Fault {
    let what = if as_field { "field" } else { "key" };
    format!("missing {what} {name}").into()
}
/// The same when it must be there. The program may have written it as a field.
#[inline(always)]
pub fn known_at<'a>(d: &'a Fields, name: &str, as_field: bool, site: &Site) -> Q<&'a Value> {
    known(d, name, site).ok_or_else(|| missing(name, as_field))
}
/// The value of any name.
#[inline(always)]
pub fn name_at<'a>(d: &'a Fields, name: &str, as_field: bool) -> Q<&'a Value> {
    d.get(name).ok_or_else(|| missing(name, as_field))
}
pub fn put(d: &mut Rc<Fields>, name: &str, x: Value, new: impl FnOnce() -> Rc<str>) {
    Rc::make_mut(d).put(name, x, new);
}
/// The same for a name that is part of the program.
#[inline(always)]
pub fn put_known(
    d: &mut Rc<Fields>,
    name: &str,
    site: &Site,
    x: Value,
    new: impl FnOnce() -> Rc<str>,
) {
    if let Some(Fields::Few(_, all)) = Rc::get_mut(d)
        && let Some((k, old)) = all.get_mut(site.last())
        && short::same(k.as_bytes(), name.as_bytes())
    {
        *old = x;
        return;
    }
    let d = Rc::make_mut(d);
    match site.position(d, name) {
        Some(i) => d.set(i, x),
        None => _ = d.put(name, x, new),
    }
}
/// From names that are all different, in their order.
pub fn fields<const N: usize>(all: [(Rc<str>, Value); N]) -> Rc<Fields> {
    Rc::new(if N <= Fields::FEW {
        Fields::ordered(all.into())
    } else {
        all.into_iter().collect()
    })
}
/// A field of a struct, which has as many as its type says.
#[inline(always)]
pub fn part(s: &Struct, place: usize) -> &Value {
    debug_assert!(place < s.values().len());
    // SAFETY: the values follow the head, and there is one for each field.
    unsafe { s.0.add(1).cast::<Value>().add(place).as_ref() }
}

/// Its values are in the order of the names.
#[inline(always)]
pub fn record<const N: usize>(shape: &'static Shape, all: [Value; N]) -> Struct {
    Struct::of(shape, all)
}

// Values whose types are only known when the program runs.
/// Both as Floats, if they are numbers and one of them is a Float.
#[inline(always)]
fn as_floats(a: &Value, b: &Value) -> Option<[f64; 2]> {
    Some(match (a, b) {
        (Value::F64(a), Value::F64(b)) => [*a, *b],
        (Value::F64(a), Value::Int(b)) => [*a, *b as f64],
        (Value::Int(a), Value::F64(b)) => [*a as f64, *b],
        _ => return None,
    })
}
#[inline(never)]
fn combine(a: &Value, op: &str, b: &Value) -> Q<Value> {
    Ok(a.clone().binary(op, b.clone())?)
}
macro_rules! operators {
    ($($name:ident $op:literal $ints:ident $reals:expr;)*) => {$(
        #[inline(always)]
        pub fn $name(a: &Value, b: &Value) -> Q<Value> {
            if let (Value::Int(a), Value::Int(b)) = (a, b) {
                return Ok(Value::Int($ints(*a, *b)?));
            }
            let with: fn(f64, f64) -> Q<f64> = $reals;
            match as_floats(a, b) {
                Some([a, b]) => Ok(Value::F64(with(a, b)?)),
                None => combine(a, $op, b),
            }
        }
    )*};
}
operators! {
    any_add "+" add |a, b| Ok(a + b);
    any_sub "-" sub |a, b| Ok(a - b);
    any_mul "*" mul |a, b| Ok(a * b);
    any_div "/" div div_real;
    any_rem "%" rem rem_real;
}
#[inline(never)]
fn compared(a: &Value, op: &str, b: &Value) -> Q<bool> {
    combine(a, op, b).map(|x| bool(&x))
}
macro_rules! tests {
    ($($name:ident $op:tt;)*) => {$(
        #[inline(always)]
        pub fn $name(a: &Value, b: &Value) -> Q<bool> {
            if let (Value::Int(a), Value::Int(b)) = (a, b) {
                return Ok(a $op b);
            }
            match as_floats(a, b) {
                Some([a, b]) => Ok(a $op b),
                None => compared(a, stringify!($op), b),
            }
        }
    )*};
}
tests! {
    any_less <;
    any_less_or_same <=;
    any_more >;
    any_more_or_same >=;
}
#[inline(always)]
pub fn any_same(a: &Value, b: &Value) -> Q<bool> {
    Ok(match (a, b) {
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::String(a), Value::String(b)) => same(a, b),
        _ => match as_floats(a, b) {
            Some([a, b]) => a == b,
            None => return compared(a, "==", b),
        },
    })
}
/// The same for a text that is part of the program. Other values are never a text.
#[inline(always)]
pub fn is_text(x: &Value, text: &str) -> bool {
    matches!(x, Value::String(s) if same(s, text))
}
/// `+` for a variable, whose type stays the same.
#[inline(always)]
pub fn add_any(x: &mut Value, more: &Value) -> Q<()> {
    match (&mut *x, more) {
        (Value::Int(x), Value::Int(y)) => *x = add(*x, *y)?,
        (Value::F64(x), Value::F64(y)) => *x += y,
        (Value::F64(x), Value::Int(y)) => *x += *y as f64,
        _ => return update_any(x, "+", all(&[lend_any(more)])),
    }
    Ok(())
}
/// A part of any value. It goes to `place` when it is not there as a value of its own.
#[inline(always)]
pub fn any_index<'a>(a: &'a Value, key: &Value, place: &'a mut Value) -> Q<&'a Value> {
    #[inline(never)]
    fn other<'a>(a: &'a Value, key: &Value, place: &'a mut Value) -> Q<&'a Value> {
        if let Value::String(name) = key
            && let Some(x) = a.part(name)
        {
            return Ok(x);
        }
        *place = index(a, key)?;
        Ok(place)
    }
    if let (Value::Array(l), Value::Int(i)) = (a, key) {
        return any_at(l, *i, place);
    }
    other(a, key, place)
}
#[inline(never)]
fn new_part(a: &Value, name: &str, as_field: bool) -> Q<Value> {
    Ok(if as_field {
        field(a, name)
    } else {
        index(a, &Value::String(name.into()))
    }?)
}
/// The same for a name that is part of the program.
#[inline(always)]
pub fn any_name<'a>(
    a: &'a Value,
    name: &str,
    as_field: bool,
    site: &Site,
    place: &'a mut Value,
) -> Q<&'a Value> {
    #[inline(never)]
    fn other<'a>(
        a: &'a Value,
        name: &str,
        as_field: bool,
        place: &'a mut Value,
    ) -> Q<&'a Value> {
        if let Some(x) = a.part(name) {
            return Ok(x);
        }
        *place = new_part(a, name, as_field)?;
        Ok(place)
    }
    if let Value::Dict(d) = a
        && let Some(x) = known(d, name, site)
    {
        return Ok(x);
    }
    other(a, name, as_field, place)
}
/// The name for a Dict.
pub fn key(x: &Value) -> Q<&str> {
    match x {
        Value::String(s) => Ok(s),
        _ => Err("expected string key".into()),
    }
}
// What `push`, `set_at` and `put` need. They look at it when all of it is there.
#[cold]
#[inline(never)]
fn invalid(f: &str) -> Fault {
    format!("invalid arguments to {f}").into()
}
#[inline(always)]
pub fn list_for<'a>(x: &'a mut Value, f: &str) -> Q<&'a mut Rc<Buffer>> {
    match x {
        Value::Array(l) => Ok(l),
        _ => Err(invalid(f)),
    }
}
#[inline(always)]
pub fn dict_for<'a>(x: &'a mut Value, f: &str) -> Q<&'a mut Rc<Fields>> {
    match x {
        Value::Dict(d) => Ok(d),
        _ => Err(invalid(f)),
    }
}
#[inline(always)]
pub fn int_for(x: &Value, f: &str) -> Q<i64> {
    match x {
        Value::Int(i) => Ok(*i),
        _ => Err(invalid(f)),
    }
}
#[inline(always)]
pub fn text_for<'a>(x: &'a Value, f: &str) -> Q<&'a str> {
    match x {
        Value::String(s) => Ok(s),
        _ => Err(invalid(f)),
    }
}

/// A function of one number, for any value.
#[inline(always)]
pub fn of_number(vm: &mut Vm, n: &str, x: &Value, f: impl Fn(f64) -> f64) -> Q<f64> {
    Ok(match x {
        Value::F64(x) => f(*x),
        Value::Int(x) => f(*x as f64),
        x => real(&vm.builtin(n, std::slice::from_ref(x))?),
    })
}
/// `sum` of any value.
#[inline(always)]
pub fn total(vm: &mut Vm, x: &Value) -> Q<Value> {
    Ok(match x {
        Value::Array(l) => Value::F64(l.sum()?),
        x => vm.builtin("sum", std::slice::from_ref(x))?,
    })
}

/// `+` for a value of any type, or something that always fails.
pub fn update_any(x: &mut Value, f: &str, args: &[Value]) -> Q<()> {
    if f == "+" && !matches!(x, Value::String(_)) {
        let sum = combine(x, "+", &args[0])?;
        return assign(x, sum);
    }
    Ok(x.update(f, args)?)
}
macro_rules! updates {
    ($($kind:ident $update:ident $take:ident $inner:ty;)*) => {$(
        pub fn $update(x: &mut $inner, f: &str, args: &[Value]) -> Q<()> {
            // SAFETY: the value goes away and comes back, and a panic ends the program.
            unsafe {
                let mut all = Value::$kind(std::ptr::read(x));
                let done = update_any(&mut all, f, args);
                std::ptr::write(x, $take(all));
                done
            }
        }
    )*};
}
updates! {
    String update_text to_text Str;
    Array update_list to_list Rc<Buffer>;
    Dict update_dict to_dict Rc<Fields>;
    Struct update_record to_record Struct;
}
/// A new value for a variable, which must have the type of the old one.
#[inline(always)]
pub fn assign(old: &mut Value, new: Value) -> Q<()> {
    // Values of one kind have one type, unless they are structs.
    let same = std::mem::discriminant(old) == std::mem::discriminant(&new);
    if !same || matches!(new, Value::Struct(_)) {
        new.check(old.ty())?
    }
    *old = new;
    Ok(())
}

/// The place of a value that nobody reads any more before it gets a new one.
pub enum Spot<'a> {
    /// Nobody else can see it.
    Alone(&'a mut Value),
    Shared(&'a Value),
    /// The array has no such value itself.
    New(Value),
}
impl<'a> Spot<'a> {
    #[inline(always)]
    pub fn in_list(l: &'a mut Rc<Buffer>, i: i64) -> Q<Self> {
        let i = i as usize;
        if Rc::get_mut(l).is_none_or(|l| !matches!(l, Buffer::Mixed(_))) {
            return Self::shared_in(l, i);
        }
        let Some(Buffer::Mixed(v)) = Rc::get_mut(l) else {
            unreachable!()
        };
        v.get_mut(i).map(Self::Alone).ok_or_else(bounds)
    }
    fn shared_in(l: &'a Buffer, i: usize) -> Q<Self> {
        match l {
            Buffer::Mixed(v) => v.get(i).map(Self::Shared),
            l => l.get(i).map(Self::New),
        }
        .ok_or_else(bounds)
    }
    #[inline(always)]
    pub fn in_dict(d: &'a mut Rc<Fields>, name: &str, as_field: bool) -> Q<Self> {
        if Rc::get_mut(d).is_none_or(|d| !d.contains_key(name)) {
            return name_at(d, name, as_field).map(Self::Shared);
        }
        let place = Rc::get_mut(d).and_then(|d| d.get_mut(name));
        Ok(Self::Alone(place.expect("the name is there")))
    }
    #[inline(always)]
    pub fn in_record(s: &'a mut Struct, place: usize) -> Self {
        if s.is_alone() {
            Self::Alone(&mut s.values_mut()[place])
        } else {
            Self::Shared(part(s, place))
        }
    }
    #[inline(always)]
    pub fn at(self, i: i64) -> Q<Self> {
        match self {
            Self::Alone(Value::Array(l)) => Self::in_list(l, i),
            Self::Shared(x) => Self::shared_in(as_list(x), i as usize),
            Self::Alone(x) => wrong(x),
            Self::New(x) => wrong(&x),
        }
    }
    #[inline(always)]
    pub fn name(self, name: &str, as_field: bool) -> Q<Self> {
        match self {
            Self::Alone(Value::Dict(d)) => Self::in_dict(d, name, as_field),
            Self::Shared(x) => name_at(as_dict(x), name, as_field).map(Self::Shared),
            Self::Alone(x) => wrong(x),
            Self::New(x) => wrong(&x),
        }
    }
    /// A part of any value.
    #[inline(always)]
    pub fn index(self, key: &Value) -> Q<Self> {
        match (self, key) {
            (Self::Alone(Value::Array(l)), Value::Int(i)) => Self::in_list(l, *i),
            (Self::Shared(Value::Array(l)), Value::Int(i)) => Self::shared_in(l, *i as usize),
            (from, Value::String(name)) => from.part(name, false),
            (Self::Alone(x), key) => Ok(Self::New(index(x, key)?)),
            (Self::Shared(x), key) => Ok(Self::New(index(x, key)?)),
            (Self::New(x), key) => Ok(Self::New(index(&x, key)?)),
        }
    }
    /// The same for a name.
    #[inline(always)]
    pub fn part(self, name: &str, as_field: bool) -> Q<Self> {
        let x: &'a Value = match self {
            Self::Alone(Value::Dict(d)) => return Self::in_dict(d, name, as_field),
            Self::Alone(x) => x,
            Self::Shared(x) => x,
            Self::New(x) => return Ok(Self::New(new_part(&x, name, as_field)?)),
        };
        match x.part(name) {
            Some(x) => Ok(Self::Shared(x)),
            None => Ok(Self::New(new_part(x, name, as_field)?)),
        }
    }
    #[inline(always)]
    pub fn field(self, place: usize) -> Self {
        match self {
            Self::Alone(Value::Struct(s)) => Self::in_record(s, place),
            Self::Shared(x) => Self::Shared(part(as_record(x), place)),
            Self::Alone(x) => wrong(x),
            Self::New(x) => wrong(&x),
        }
    }
    /// The value. If nobody else can see the place, an empty value stays there.
    #[inline(always)]
    pub fn take(self) -> Value {
        match self {
            Self::Alone(x) => std::mem::replace(x, Value::Unit),
            Self::Shared(x) => x.clone(),
            Self::New(x) => x,
        }
    }
}
