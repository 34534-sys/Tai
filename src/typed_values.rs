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
    )*};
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
    if let Buffer::Mixed(v) = l {
        return v.get(i as usize).ok_or_else(bounds);
    }
    *place = l.get(i as usize).ok_or_else(bounds)?;
    Ok(place)
}
pub fn push(l: &mut Rc<Buffer>, x: Value) {
    if let Some(Buffer::Mixed(v)) = Rc::get_mut(l)
        && !v.is_empty()
    {
        v.push(x)
    } else {
        write(l, None, x)
    }
}
pub fn set(l: &mut Rc<Buffer>, i: i64, x: Value) -> Q<()> {
    let i = i as usize;
    if i >= l.len() {
        return Err(bounds());
    }
    if let Some(Buffer::Mixed(v)) = Rc::get_mut(l) {
        v[i] = x
    } else {
        write(l, Some(i), x)
    }
    Ok(())
}

// Dicts and structs.
/// The value of a name, which the program may have written as a field.
#[inline(always)]
pub fn name_at<'a>(d: &'a Fields, name: &str, as_field: bool) -> Q<&'a Value> {
    #[cold]
    #[inline(never)]
    fn missing(name: &str, as_field: bool) -> Fault {
        let what = if as_field { "field" } else { "key" };
        format!("missing {what} {name}").into()
    }
    d.get(name).ok_or_else(|| missing(name, as_field))
}
pub fn put(d: &mut Rc<Fields>, name: &str, x: Value, new: impl FnOnce() -> Rc<str>) {
    Rc::make_mut(d).put(name, x, new);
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

/// `push`, `set_at`, `put` or `+` for a value of any type.
pub fn update_any(x: &mut Value, f: &str, args: &[Value]) -> Q<()> {
    if f == "+" && !matches!(x, Value::String(_)) {
        let sum = combined(x.clone(), "+", args[0].clone())?;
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
pub fn assign(old: &mut Value, new: Value) -> Q<()> {
    new.check(old.ty())?;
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
