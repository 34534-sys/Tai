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
