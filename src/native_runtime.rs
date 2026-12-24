// Embedded only in generated programs. The operator or function is known there while
// compiling, so that the usual kinds of values need no search at run time.
/// `a op b`, with two numbers of the same kind decided right where it is used.
#[inline(always)]
fn combined(a: Value, op: &str, b: Value) -> R<Value> {
    if let (Value::Int(x), Value::Int(y)) = (&a, &b) {
        return integers(*x, op, *y);
    }
    if let (&Value::F64(x), &Value::F64(y)) = (&a, &b) {
        match op.as_bytes() {
            b"+" => return Ok(Value::F64(x + y)),
            b"-" => return Ok(Value::F64(x - y)),
            b"*" => return Ok(Value::F64(x * y)),
            b"/" if y != 0. => return Ok(Value::F64(x / y)),
            b"<" => return Ok(Value::Bool(x < y)),
            b">" => return Ok(Value::Bool(x > y)),
            b"<=" => return Ok(Value::Bool(x <= y)),
            b">=" => return Ok(Value::Bool(x >= y)),
            _ => (),
        }
    }
    a.binary(op, b)
}
fn holds(x: &Value, key: &Value) -> R<bool> {
    match (x, key) {
        (Value::Dict(_) | Value::Struct(_), Value::String(k)) => Ok(x.part(k).is_some()),
        _ => Err("invalid dictionary arguments".into()),
    }
}
/// The same as `update`, which takes over whatever is unusual.
impl Value {
    fn put(&mut self, key: &Value, x: Value) -> R<()> {
        if let (Self::Dict(fields), Self::String(key)) = (&mut *self, key) {
            Rc::make_mut(fields).put(key, x, || key.as_str().into());
            return Ok(());
        }
        self.update("put", &[key.clone(), x])
    }
    fn push(&mut self, x: Value) -> R<()> {
        let Self::Array(items) = self else {
            return self.update("push", &[x]);
        };
        if let Some(Buffer::Mixed(v)) = Rc::get_mut(items)
            && !v.is_empty()
        {
            v.push(x)
        } else {
            Buffer::write(items, None, &x)
        }
        Ok(())
    }
    fn set_at(&mut self, i: &Value, x: Value) -> R<()> {
        if let (Self::Array(items), Self::Int(i)) = (&mut *self, i)
            && (*i as usize) < items.len()
        {
            Buffer::write(items, Some(*i as usize), &x);
            return Ok(());
        }
        self.update("set_at", &[i.clone(), x])
    }
    fn append(&mut self, x: Value) -> R<()> {
        if let (Self::String(s), Self::String(t)) = (&mut *self, &x) {
            s.push_str(t);
            return Ok(());
        }
        self.update("+", &[x])
    }
}
