// Embedded only in generated programs whose operations need no container or AI runtime.
type R<T> = Result<T, String>;
#[derive(Clone)]
enum Value {
    Int(i64),
    F64(f64),
    Bool(bool),
    String(Rc<String>),
    Unit,
}
impl Value {
    fn int(&self) -> R<i64> {
        if let Self::Int(x) = self {
            Ok(*x)
        } else {
            Err(format!("expected Int, got {}", self.ty()))
        }
    }
    fn ty(&self) -> &'static str {
        match self {
            Self::Int(_) => "Int",
            Self::F64(_) => "Float64",
            Self::Bool(_) => "Bool",
            Self::String(_) => "String",
            Self::Unit => "Unit",
        }
    }
    fn check(&self, t: &str) -> R<()> {
        if t.is_empty() || t == self.ty() {
            Ok(())
        } else {
            Err(format!("expected {t}, got {}", self.ty()))
        }
    }
}
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(x) => x.fmt(f),
            Self::F64(x) => x.fmt(f),
            Self::Bool(x) => x.fmt(f),
            Self::String(x) => f.write_str(x),
            Self::Unit => f.write_str("()"),
        }
    }
}
impl Vm {
    fn standard(&mut self, name: &str, values: &[Value]) -> R<Value> {
        debug_assert_eq!(name, "print");
        print_values(values).map_err(|e| e.to_string())?;
        Ok(Value::Unit)
    }
}
