// Puts the values of every call in the order of the function, before anything looks at the
// program: those with a name go to their place, and those that a call leaves out get what the
// function says about them. What checks and runs a program only knows values in their order.
use super::*;
use quick::HashMap;

/// The parameters of a function or the fields of a struct.
#[derive(Clone, Default)]
pub struct Shape {
    names: Vec<Rc<str>>,
    /// What the last ones are when a call says nothing about them.
    given: Vec<Expr>,
}
impl Shape {
    pub fn function(f: &Function) -> Self {
        Self {
            names: f.0.iter().map(|p| p.0.clone()).collect(),
            given: f.4.clone(),
        }
    }
    pub fn fields(fields: &[(Rc<str>, String)]) -> Self {
        Self {
            names: fields.iter().map(|f| f.0.clone()).collect(),
            given: vec![],
        }
    }
    fn settle(&self, n: &str, args: &mut Vec<Expr>) -> R<()> {
        let all = self.names.len();
        let least = all - self.given.len();
        if !named(args) {
            if self.given.is_empty() || args.len() == all {
                return Ok(());
            }
            if !(least..all).contains(&args.len()) {
                return Err(format!("{n} expects {least} to {all} arguments"));
            }
            args.extend_from_slice(&self.given[args.len() - least..]);
            return Ok(());
        }
        let mut places = vec![None; all];
        for (i, x) in std::mem::take(args).into_iter().enumerate() {
            let (at, x) = match x {
                Expr::Named(k, x) => {
                    let at = self.names.iter().position(|n| *n == k);
                    let known = || format!("{n} has no parameter '{k}', it has {}", self.list());
                    let at = at.ok_or_else(known)?;
                    if places[at].is_some() {
                        return Err(format!("'{k}' has a value already"));
                    }
                    (at, *x)
                }
                x => (i, x),
            };
            let count = || match least == all {
                true => format!("{n} expects {all} arguments"),
                false => format!("{n} expects {least} to {all} arguments"),
            };
            *places.get_mut(at).ok_or_else(count)? = Some(x)
        }
        for (i, x) in places.into_iter().enumerate() {
            args.push(match (x, i.checked_sub(least)) {
                (Some(x), _) => x,
                (None, Some(i)) => self.given[i].clone(),
                (None, None) => return Err(format!("{n} needs a value for '{}'", self.names[i])),
            })
        }
        Ok(())
    }
    fn list(&self) -> String {
        match self.names.as_slice() {
            [] => "none".into(),
            all => all.join(", "),
        }
    }
}
/// The parameters with names of a built-in function.
fn options(n: &str) -> Option<Shape> {
    Some(match n {
        "sort" => Shape {
            names: ["items", "order"].map(shared).into(),
            // What a call leaves out here stays out.
            given: vec![],
        },
        // The names of the axes, and `y` for a chart that has none.
        "chart" => Shape {
            names: chart::NAMES.map(shared).into(),
            given: vec![Expr::Lit(Value::String("".into())); 4],
        },
        "conv" => Shape {
            names: ["inputs", "outputs", "size", "stride", "padding"]
                .map(shared)
                .into(),
            given: vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Int(0))],
        },
        "max_pool" => Shape {
            names: ["size", "stride"].map(shared).into(),
            given: vec![],
        },
        _ => return None,
    })
}
/// Settles all calls of a program. `known` finds what an earlier program defined.
pub fn settle(b: &mut Block, known: &dyn Fn(&str) -> Option<Shape>) -> R<()> {
    let mut own = HashMap::default();
    for (_, s) in b.iter() {
        match s {
            Stmt::Def(n, f) if !n.contains('#') => own.insert(n.clone(), Shape::function(f)),
            Stmt::Struct(n, fields) => own.insert(n.clone(), Shape::fields(fields)),
            _ => None,
        };
    }
    block(b, &Known { own, old: known })
}
struct Known<'a> {
    own: HashMap<String, Shape>,
    old: &'a dyn Fn(&str) -> Option<Shape>,
}

fn block(b: &mut Block, known: &Known) -> R<()> {
    for (line, s) in b {
        let done = match s {
            Stmt::Import(_) | Stmt::Struct(..) | Stmt::Break | Stmt::Continue => Ok(()),
            Stmt::Def(_, f) => match block(&mut f.2, known) {
                Err(e) => Err(f.annotate(e)),
                done => done,
            },
            Stmt::Bind(.., e) | Stmt::Set(_, e) | Stmt::Return(e) | Stmt::Eval(e) => expr(e, known),
            Stmt::If(e, a, b) => expr(e, known)
                .and_then(|()| block(a, known))
                .and_then(|()| block(b, known)),
            Stmt::While(_, e, b) | Stmt::Each(_, _, e, b) => {
                expr(e, known).and_then(|()| block(b, known))
            }
            Stmt::For(_, _, a, b, body) => expr(a, known)
                .and_then(|()| expr(b, known))
                .and_then(|()| block(body, known)),
        };
        done.map_err(|e| at_line(line, e))?
    }
    Ok(())
}
fn named(args: &[Expr]) -> bool {
    args.iter().any(|x| matches!(x, Expr::Named(..)))
}
fn expr(e: &mut Expr, known: &Known) -> R<()> {
    use Expr::*;
    let all = |all: &mut Vec<Expr>| all.iter_mut().try_for_each(|x| expr(x, known));
    match e {
        Lit(_) | Name(_) => Ok(()),
        Fn(_, xs) | Array(xs) => all(xs),
        Dict(xs) => xs.iter_mut().try_for_each(|(_, x)| expr(x, known)),
        Field(x, _) | Not(x) | Named(_, x) => expr(x, known),
        Index(a, b) | Binary(_, a, b) => expr(a, known).and_then(|()| expr(b, known)),
        Apply(f, n, args) => {
            expr(f, known)?;
            all(args)?;
            match named(args) {
                true if n.is_empty() => {
                    Err("a function in a value takes only values, no names".into())
                }
                true => Err(format!(
                    "{n} is a variable, so its function takes only values, no names"
                )),
                false => Ok(()),
            }
        }
        Call(n, args) => {
            all(args)?;
            if let Some(shape) = known.own.get(&**n) {
                return shape.settle(called(n), args);
            }
            match (known.old)(n) {
                Some(shape) => shape.settle(called(n), args),
                None if (named(args) || n == "chart")
                    && let Some(shape) = options(n) =>
                {
                    shape.settle(n, args)
                }
                None if named(args) && check::is_built_in(n) => {
                    Err("expected ')', found '='".into())
                }
                // The check knows best what to say about a name that means nothing.
                None => {
                    for x in args {
                        if let Named(_, inner) = x {
                            *x = std::mem::replace(inner, Lit(Value::Unit))
                        }
                    }
                    Ok(())
                }
            }
        }
    }
}
