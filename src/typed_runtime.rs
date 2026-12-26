// Embedded only in generated programs, as the module `t`: what code with known types needs for
// numbers, texts and errors. See `rust.rs`.
use super::*;

/// Why the program stops. It is one word, so that most results fit in registers.
pub struct Fault(Box<String>);
pub type Q<T> = Result<T, Fault>;
impl From<String> for Fault {
    #[cold]
    #[inline(never)]
    fn from(e: String) -> Self {
        Self(Box::new(e))
    }
}
impl From<&str> for Fault {
    #[cold]
    #[inline(never)]
    fn from(e: &str) -> Self {
        Self(Box::new(e.into()))
    }
}
impl From<Fault> for String {
    fn from(e: Fault) -> Self {
        *e.0
    }
}
macro_rules! faults {
    ($($name:ident $text:literal)*) => {$(
        #[cold]
        #[inline(never)]
        pub fn $name() -> Fault {
            $text.into()
        }
    )*};
}
faults! {
    overflow "integer overflow"
    by_zero "division by zero"
    bounds "index out of bounds"
    deep "call depth exceeded"
    shift "a shift must be 0 to 63 places"
}
#[inline(always)]
pub fn shifted(places: i64) -> Q<i64> {
    match places {
        0..=63 => Ok(places),
        _ => Err(shift()),
    }
}
#[inline(always)]
pub fn add(a: i64, b: i64) -> Q<i64> {
    a.checked_add(b).ok_or_else(overflow)
}
#[inline(always)]
pub fn sub(a: i64, b: i64) -> Q<i64> {
    a.checked_sub(b).ok_or_else(overflow)
}
#[inline(always)]
pub fn mul(a: i64, b: i64) -> Q<i64> {
    a.checked_mul(b).ok_or_else(overflow)
}
#[inline(always)]
pub fn div(a: i64, b: i64) -> Q<i64> {
    if b == 0 {
        return Err(by_zero());
    }
    a.checked_div(b).ok_or_else(overflow)
}
#[inline(always)]
pub fn rem(a: i64, b: i64) -> Q<i64> {
    if b == 0 {
        return Err(by_zero());
    }
    a.checked_rem(b).ok_or_else(overflow)
}
#[inline(always)]
pub fn div_real(a: f64, b: f64) -> Q<f64> {
    if b == 0. { Err(by_zero()) } else { Ok(a / b) }
}
#[inline(always)]
pub fn rem_real(a: f64, b: f64) -> Q<f64> {
    if b == 0. { Err(by_zero()) } else { Ok(a % b) }
}
/// `int`, or `round` to the nearest one.
#[inline(always)]
pub fn whole(x: f64, nearest: bool) -> Q<i64> {
    #[cold]
    #[inline(never)]
    fn none(x: f64) -> Fault {
        if x.is_finite() {
            "integer overflow"
        } else {
            "expected a finite number"
        }
        .into()
    }
    // So large that they have no fraction, so the limits are the same before rounding. NaN is
    // not between them either.
    if !(-9223372036854775808.0..9223372036854775808.0).contains(&x) {
        return Err(none(x));
    }
    Ok(if nearest { x.round() } else { x } as i64)
}
/// The same as `math::power`, which small programs do not have.
#[inline(always)]
pub fn power(x: f64, y: f64) -> f64 {
    if y == 2. {
        return x * x;
    }
    std::hint::black_box(x).powf(std::hint::black_box(y))
}
/// For the place of a value that is never there.
pub fn never<T>() -> T {
    unreachable!()
}

/// A value that is only looked at. It still belongs to somebody else.
#[repr(transparent)]
pub(super) struct Lent<'a>(
    std::mem::ManuallyDrop<Value>,
    std::marker::PhantomData<&'a Value>,
);
impl Lent<'_> {
    pub fn new(x: Value) -> Self {
        Self(std::mem::ManuallyDrop::new(x), std::marker::PhantomData)
    }
}
impl std::ops::Deref for Lent<'_> {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.0
    }
}
/// The same values for a function that takes any.
#[inline(always)]
pub fn all<'a, const N: usize>(v: &'a [Lent<'_>; N]) -> &'a [Value] {
    // SAFETY: a lent value is a value.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), N) }
}
#[inline(always)]
pub fn lend_int<'a>(x: i64) -> Lent<'a> {
    Lent::new(Value::Int(x))
}
#[inline(always)]
pub fn lend_real<'a>(x: f64) -> Lent<'a> {
    Lent::new(Value::F64(x))
}
#[inline(always)]
pub fn lend_bool<'a>(x: bool) -> Lent<'a> {
    Lent::new(Value::Bool(x))
}
#[inline(always)]
pub fn lend_unit<'a>(_: ()) -> Lent<'a> {
    Lent::new(Value::Unit)
}
/// The types of values were known when the program was compiled.
#[cold]
#[inline(never)]
fn wrong(x: &Value) -> ! {
    panic!("a value of another type: {}", x.ty())
}
#[cold]
#[inline(never)]
fn unlike(x: &Value, ty: &str) -> Fault {
    format!("expected {ty}, got {}", x.ty()).into()
}
macro_rules! numbers {
    ($($kind:ident $name:literal $get:ident $need:ident $inner:ty;)*) => {$(
        #[inline(always)]
        pub fn $get(x: &Value) -> $inner {
            match x {
                Value::$kind(x) => *x,
                x => wrong(x),
            }
        }
        #[inline(always)]
        pub fn $need(x: &Value) -> Q<$inner> {
            match x {
                Value::$kind(x) => Ok(*x),
                x => Err(unlike(x, $name)),
            }
        }
    )*};
}
numbers! {
    Int "Int" int need_int i64;
    F64 "Float64" real need_real f64;
    Bool "Bool" bool need_bool bool;
}
#[inline(always)]
pub fn unit(_: &Value) {}
macro_rules! values {
    ($($kind:ident $look:ident $take:ident $lend:ident $inner:ty;)*) => {$(
        #[inline(always)]
        pub fn $look(x: &Value) -> &$inner {
            match x {
                Value::$kind(x) => x,
                x => wrong(x),
            }
        }
        #[inline(always)]
        pub fn $take(x: Value) -> $inner {
            match x {
                Value::$kind(x) => x,
                x => wrong(&x),
            }
        }
        #[inline(always)]
        pub fn $lend(x: &$inner) -> Lent<'_> {
            // SAFETY: nobody ends the copy, and the value stays where it is meanwhile.
            Lent::new(Value::$kind(unsafe { std::ptr::read(x) }))
        }
    )*};
}
macro_rules! needed {
    ($($kind:ident $name:literal $need:ident $inner:ty;)*) => {$(
        #[inline(always)]
        pub fn $need(x: &Value) -> Q<&$inner> {
            match x {
                Value::$kind(x) => Ok(x),
                x => Err(unlike(x, $name)),
            }
        }
    )*};
}
values! { String as_text to_text lend_text Str; }
needed! { String "String" need_text Str; }

/// Whether two texts are the same.
#[inline(always)]
pub fn same(a: &str, b: &str) -> bool {
    short::same(a.as_bytes(), b.as_bytes())
}
#[inline(always)]
pub fn letter(s: &Str, i: i64) -> Q<Str> {
    s.letter(i as usize).ok_or_else(bounds)
}
/// One text after another. Nothing is copied for empty text.
pub fn two(a: &Str, b: &Str) -> Str {
    if b.is_empty() {
        a.clone()
    } else if a.is_empty() {
        b.clone()
    } else {
        Str::of(&[a, b])
    }
}
pub fn name(s: &str) -> Rc<str> {
    s.into()
}
pub fn text_of(x: f64) -> Str {
    match Decimal::new(x, false) {
        Some(x) => x.as_str().into(),
        None => Str::show(&x),
    }
}
pub fn add_real(s: &mut Str, x: f64) {
    match Decimal::new(x, false) {
        Some(x) => s.push_str(x.as_str()),
        None => add_shown(s, &x),
    }
}
pub fn add_bool(s: &mut Str, x: bool) {
    s.push_str(if x { "true" } else { "false" })
}
pub fn add_shown(s: &mut Str, x: &impl std::fmt::Display) {
    let done = std::fmt::Write::write_fmt(s, format_args!("{x}"));
    done.expect("writing to text cannot fail")
}
/// Gets a text ready for so many more bytes. One that is short, or that others have too, gets
/// just as much room as it needs.
pub fn longer(s: &mut Str, more: usize) {
    const LONG: usize = 256;
    if s.len() < LONG || !s.is_alone() {
        let mut new = Str::with_room(s.len() + more);
        new.push_str(s);
        *s = new
    }
}
