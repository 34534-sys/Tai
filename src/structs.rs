// Structs. One block of memory has the number of owners, what all structs of the type share
// and the values of the fields, which are in the order of their names.

/// What all structs of a type share. It stays until the program ends.
#[derive(PartialEq, Debug)]
struct Shape {
    name: &'static str,
    /// The names of the fields, in order.
    fields: &'static [&'static str],
}
impl Shape {
    fn place(&self, field: &str) -> Option<usize> {
        self.fields.iter().position(|f| *f == field)
    }
}
struct Struct(std::ptr::NonNull<StructHead>);
/// The start of the block. The values come after it.
#[repr(C)]
struct StructHead {
    owners: std::cell::Cell<usize>,
    shape: &'static Shape,
}
impl Struct {
    fn layout(fields: usize) -> std::alloc::Layout {
        let size = size_of::<StructHead>() + fields * size_of::<Value>();
        let layout = std::alloc::Layout::from_size_align(size, align_of::<StructHead>());
        layout.expect("the program has room for the names")
    }
    /// The values are in the order of the names. Fields without one are Unit.
    fn new(shape: &'static Shape, values: impl IntoIterator<Item = Value>) -> Self {
        let layout = Self::layout(shape.fields.len());
        // SAFETY: the block has room for the head and one value for each field.
        unsafe {
            #[allow(clippy::cast_ptr_alignment, reason = "the layout says so")]
            let at = std::alloc::alloc(layout).cast::<StructHead>();
            let Some(at) = std::ptr::NonNull::new(at) else {
                std::alloc::handle_alloc_error(layout)
            };
            at.write(StructHead {
                owners: std::cell::Cell::new(1),
                shape,
            });
            let first = at.add(1).cast::<Value>();
            let mut values = values.into_iter();
            for i in 0..shape.fields.len() {
                first.add(i).write(values.next().unwrap_or(Value::Unit))
            }
            Self(at)
        }
    }
    fn head(&self) -> &StructHead {
        // SAFETY: the block is there as long as it has an owner.
        unsafe { self.0.as_ref() }
    }
    fn shape(&self) -> &'static Shape {
        self.head().shape
    }
    fn values(&self) -> &[Value] {
        // SAFETY: the head is followed by as many values as there are fields.
        unsafe {
            let first = self.0.add(1).cast().as_ptr();
            std::slice::from_raw_parts(first, self.shape().fields.len())
        }
    }
    /// For a new struct, which nobody else has yet.
    fn values_mut(&mut self) -> &mut [Value] {
        assert!(self.head().owners.get() == 1, "structs do not change");
        // SAFETY: as above, and there is no other owner.
        unsafe {
            let first = self.0.add(1).cast().as_ptr();
            std::slice::from_raw_parts_mut(first, self.shape().fields.len())
        }
    }
    fn get(&self, field: &str) -> Option<&Value> {
        self.shape().place(field).map(|i| &self.values()[i])
    }
    fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.shape().fields.iter().copied().zip(self.values())
    }
    #[inline(never)]
    fn free(&mut self) {
        let layout = Self::layout(self.shape().fields.len());
        // SAFETY: the last owner is gone, and nobody looks at the block after this.
        unsafe {
            std::ptr::drop_in_place(self.values_mut());
            std::alloc::dealloc(self.0.as_ptr().cast(), layout)
        }
    }
}
impl Value {
    /// A field of a struct. Compiled programs know that it is one, and where the field is.
    #[allow(dead_code)]
    fn nth(&self, place: usize) -> &Value {
        match self {
            Self::Struct(s) => &s.values()[place],
            _ => unreachable!("not a struct"),
        }
    }
}
impl Clone for Struct {
    fn clone(&self) -> Self {
        let owners = &self.head().owners;
        owners.set(owners.get() + 1);
        Self(self.0)
    }
}
impl Drop for Struct {
    fn drop(&mut self) {
        let owners = &self.head().owners;
        match owners.get() {
            1 => self.free(),
            n => owners.set(n - 1),
        }
    }
}
impl PartialEq for Struct {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (self.shape(), other.shape());
        (std::ptr::eq(a, b) || a == b) && self.values() == other.values()
    }
}
