// Functions as values: making them, calling them, and the built-in functions that call one again
// and again. All of this needs the program, so only its `Vm` can do it.
use super::*;
use Value::{Array, Bool, Function as Fun};

/// How many arguments a built-in function gives to the one that is its last argument.
pub fn gives(name: &str) -> Option<usize> {
    match name {
        "map" | "filter" | "sort_by" => Some(1),
        "reduce" => Some(2),
        _ => None,
    }
}
/// What they take and give, unless it is a `filter` for a table.
pub fn signature(name: &str, args: &[&str]) -> Option<(&'static [&'static str], &'static str)> {
    Some(match (name, args) {
        ("filter", [_, f]) if collection(f).0 != "Array" => (&["Array", "fn"], "Array"),
        ("map" | "sort_by", _) => (&["Array", "fn"], "Array"),
        ("reduce", _) => (&["Array", "", "fn"], ""),
        _ => return None,
    })
}
impl Closure {
    pub fn new(name: Rc<str>, taken: Vec<Value>) -> Self {
        Self {
            name,
            at: std::cell::Cell::new(Word::UNKNOWN),
            taken,
        }
    }
}
/// The name of the pieces of machine code that make a value of a function, and call one. No
/// program can write them. After the second comes the name of the variable.
pub const MAKE: &str = "fn";
pub const CALL: &str = "()";

impl Vm {
    /// The function with this name as a value.
    #[inline(never)]
    pub fn function_value(&self, n: &Rc<str>, taken: Vec<Value>) -> R<Value> {
        let own = self.functions.contains_key(&**n) || self.structs.contains_key(&**n);
        if !own {
            if n.as_ref() == "fail" || !check::is_built_in(n) {
                return Err(unknown(n));
            }
            if let Some(e) = check::only_called(n) {
                return Err(e);
            }
        }
        Ok(Fun(Rc::new(Closure::new(n.clone(), taken))))
    }
    fn meant(&mut self, f: &Closure) -> Callee {
        self.callee(&f.name, &f.at)
    }
    /// Calls a value. A variable that holds none may have the name of a function.
    #[inline(never)]
    pub fn call_value(&mut self, f: &Value, n: &str, args: Vec<Value>) -> R<Value> {
        if let Fun(f) = f {
            let callee = self.meant(f);
            return self.give(&callee, f, args);
        }
        if n.is_empty() {
            return Err(f.unexpected("fn"));
        }
        let n = Word::from(n);
        let callee = self.callee(&n.name, &n.at);
        self.give(&callee, &Closure::new(n.name, vec![]), args)
    }
    /// Calls a function whose meaning is known.
    fn give(&mut self, callee: &Callee, f: &Closure, args: Vec<Value>) -> R<Value> {
        let mut all = args;
        if !f.taken.is_empty() {
            let mut first = Vec::with_capacity(f.taken.len() + all.len());
            first.extend_from_slice(&f.taken);
            first.append(&mut all);
            all = first
        }
        match callee {
            Callee::Function(own) | Callee::Pure(_, own) => {
                let f = &own.f;
                let given = f.0.len() - f.4.len();
                if (given..f.0.len()).contains(&all.len()) {
                    for x in &f.4[all.len() - given..] {
                        let x = self.eval(x)?;
                        all.push(x)
                    }
                }
                if all.len() != f.0.len() {
                    return Err(self.wrong_count(own));
                }
                match callee {
                    Callee::Pure(pure, own) => self.call_pure(pure, own, all),
                    _ => self.call_own(own, all),
                }
            }
            Callee::Struct(schema) => self.create_of(schema, all),
            Callee::Other => self.other(&f.name, &all),
            _ => self.call_simple(callee, &f.name, &all),
        }
    }
    fn wrong_count(&self, own: &hot::Own) -> String {
        let name = own.name();
        // What it takes from around it is nobody's business.
        let taken = |x: &&(Rc<str>, String)| !shown_parameters(name).any(|n| *n == *x.0);
        let hidden = match name.contains('#') {
            true => own.f.0.iter().take_while(taken).count(),
            false => 0,
        };
        format!(
            "{} expects {} arguments",
            called(name),
            own.f.0.len() - hidden
        )
    }
    /// The same for one or two arguments, which mostly need no list of them.
    fn give_few<const N: usize>(
        &mut self,
        callee: &Callee,
        f: &Closure,
        args: [Value; N],
    ) -> R<Value> {
        if f.taken.is_empty() {
            match callee {
                Callee::Function(own) if own.f.0.len() == N => return self.call_own(own, args),
                Callee::Pure(pure, own) if own.f.0.len() == N => {
                    return self.call_pure(pure, own, args);
                }
                _ => {}
            }
        }
        self.give(callee, f, args.into())
    }
    /// `map` and the like. None: it is not about functions.
    pub fn higher(&mut self, n: &str, v: &[Value]) -> Option<R<Value>> {
        gives(n)?;
        match v {
            [Array(items), Fun(f)] if n != "reduce" => Some(match n {
                "map" => self.map(items, f),
                "filter" => self.keep(items, f),
                _ => self.sort_by(items, f),
            }),
            [Array(items), start, Fun(f)] if n == "reduce" => {
                Some(self.reduce(items, start.clone(), f))
            }
            _ if n == "filter" && !matches!(v, [Array(_), _] | [_, Fun(_)]) => None,
            _ => {
                let types: Vec<_> = v.iter().map(Value::ty).collect();
                let (wanted, _) = signature(n, &types)?;
                if wanted.len() != v.len() {
                    return Some(Err(format!("{n} expects {} arguments", wanted.len())));
                }
                let wrong = v.iter().zip(wanted).find_map(|(x, t)| x.check(t).err());
                wrong.map(Err)
            }
        }
    }
    fn map(&mut self, items: &Rc<Buffer>, f: &Closure) -> R<Value> {
        let callee = self.meant(f);
        let mut out = Vec::with_capacity(items.len());
        for x in items.iter() {
            out.push(self.give_few(&callee, f, [x])?)
        }
        Ok(Array(Rc::new(out.into())))
    }
    fn keep(&mut self, items: &Rc<Buffer>, f: &Closure) -> R<Value> {
        let callee = self.meant(f);
        let mut places = vec![];
        for (i, x) in items.iter().enumerate() {
            match self.give_few(&callee, f, [x])? {
                Bool(true) => places.push(i),
                Bool(false) => {}
                x => return Err(x.unexpected("Bool")),
            }
        }
        Ok(Array(Rc::new(items.pick(places.into_iter()))))
    }
    fn reduce(&mut self, items: &Rc<Buffer>, start: Value, f: &Closure) -> R<Value> {
        let callee = self.meant(f);
        let mut all = start;
        for x in items.iter() {
            all = self.give_few(&callee, f, [all, x])?
        }
        Ok(all)
    }
    /// From the lowest key to the highest. Items with equal keys stay in their order.
    fn sort_by(&mut self, items: &Rc<Buffer>, f: &Closure) -> R<Value> {
        let Array(keys) = self.map(items, f)? else {
            unreachable!()
        };
        let places = lists::places("sort_by", &keys)?;
        Ok(Array(Rc::new(items.pick(places.into_iter()))))
    }
}
/// The parameters in the name of a function without one: `fn(a, b)#7`.
fn shown_parameters(name: &str) -> impl Iterator<Item = &str> {
    let inside = called(name).strip_prefix("fn(");
    let inside = inside.and_then(|x| x.strip_suffix(')'));
    inside.unwrap_or("").split(", ").filter(|x| !x.is_empty())
}
