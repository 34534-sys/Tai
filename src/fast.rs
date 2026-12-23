// Specialize pure integer expressions once, retaining checked arithmetic.
// No user calls except self-recursion. Unsupported shapes stay in the interpreter.
use super::*;
use crate::ir::Op;
use std::cell::{Cell, RefCell};
pub const DEEPEST: usize = 128;
pub enum Node {
    Const(i64),
    Input,
    Acc,
    Index(Rc<Buffer>, Box<Node>),
    Call(Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
}
struct Context<'a> {
    vm: &'a Vm,
    input: &'a str,
    acc: Option<&'a str>,
    function: Option<&'a str>,
}
impl Context<'_> {
    fn lower(&self, e: &Expr) -> Option<Node> {
        use Expr::*;
        match e {
            Lit(Value::Int(x)) => Some(Node::Const(*x)),
            Name(n) if n == self.input => Some(Node::Input),
            Name(n) if Some(n.as_str()) == self.acc => Some(Node::Acc),
            Name(n) if self.function.is_none() => Some(Node::Const(self.vm.read(n)?.0.int().ok()?)),
            Index(a, i) if self.function.is_none() => {
                let Name(n) = &**a else { return None };
                if n == self.input {
                    return None;
                }
                let Value::Array(v) = &self.vm.read(n)?.0 else {
                    return None;
                };
                Some(Node::Index(v.clone(), Box::new(self.lower(i)?)))
            }
            Call(n, args) if Some(n.as_str()) == self.function && args.len() == 1 => {
                Some(Node::Call(Box::new(self.lower(&args[0])?)))
            }
            Binary(op, a, b) => Some(Node::Binary(
                match op.as_str() {
                    "+" => Op::Add,
                    "-" => Op::Sub,
                    "*" => Op::Mul,
                    "/" => Op::Div,
                    "%" => Op::Rem,
                    _ => return None,
                },
                Box::new(self.lower(a)?),
                Box::new(self.lower(b)?),
            )),
            _ => None,
        }
    }
}
impl Node {
    fn eval(&self, x: i64, s: i64, f: Option<(&Pure, &RefCell<jit::Jit>)>, depth: usize) -> R<i64> {
        let eval = |n: &Node| n.eval(x, s, f, depth);
        match self {
            Self::Const(v) => Ok(*v),
            Self::Input => Ok(x),
            Self::Acc => Ok(s),
            Self::Index(v, i) => v.int_at(eval(i)? as usize),
            Self::Call(a) => {
                let (own, jit) = f.unwrap();
                own.run(jit, eval(a)?, depth + 1)
            }
            Self::Binary(op, a, b) => {
                let (a, b) = (eval(a)?, eval(b)?);
                match op {
                    Op::Add => a.checked_add(b),
                    Op::Sub => a.checked_sub(b),
                    Op::Mul => a.checked_mul(b),
                    Op::Div | Op::Rem if b == 0 => return Err("division by zero".into()),
                    Op::Div => a.checked_div(b),
                    Op::Rem => a.checked_rem(b),
                }
                .ok_or_else(|| "integer overflow".into())
            }
        }
    }
}
pub struct Pure {
    pub cases: Vec<(Node, Node, Node)>,
    pub last: Node,
    code: Cell<jit::Code<jit::CallCode>>,
}
impl Pure {
    pub fn compile(vm: &Vm, n: &str, f: &Function) -> Option<Self> {
        let [(arg, t)] = f.0.as_slice() else {
            return None;
        };
        if !matches!(t.as_str(), "" | "Int") || !matches!(f.1.as_str(), "" | "Int") {
            return None;
        }
        let ctx = Context {
            vm,
            input: arg,
            acc: None,
            function: Some(n),
        };
        let ((_, Stmt::Return(last)), guards) = f.2.split_last()? else {
            return None;
        };
        let mut cases = vec![];
        for (_, stmt) in guards {
            let Stmt::If(Expr::Binary(op, a, b), yes, no) = stmt else {
                return None;
            };
            if op != "<=" || !no.is_empty() {
                return None;
            }
            let [(_, Stmt::Return(v))] = yes.as_slice() else {
                return None;
            };
            cases.push((ctx.lower(a)?, ctx.lower(b)?, ctx.lower(v)?))
        }
        Some(Self {
            cases,
            last: ctx.lower(last)?,
            code: Cell::new(jit::Code::Cold(0)),
        })
    }
    pub fn run(&self, jit: &RefCell<jit::Jit>, x: i64, depth: usize) -> R<i64> {
        if depth > DEEPEST {
            return Err("call depth exceeded".into());
        }
        if let jit::Code::Cold(calls) = self.code.get() {
            self.code.set(jit.borrow_mut().call_code(self, calls))
        }
        if let jit::Code::Ready(code) = self.code.get() {
            let mut result = 0;
            // SAFETY: the code was made for this function, `result` outlives the call, and
            // the engine that owns the code lives in the same Vm.
            if unsafe { code(x, depth as i64, &mut result) } == 0 {
                return Ok(result);
            }
            // Interpret from here on, or every level of the failed call would try again.
            self.code.set(jit::Code::Never)
        }
        let eval = |n: &Node| n.eval(x, 0, Some((self, jit)), depth);
        for (a, b, v) in &self.cases {
            if eval(a)? <= eval(b)? {
                return eval(v);
            }
        }
        eval(&self.last)
    }
}
impl Vm {
    // The interpreter reads variables all the time. Left to the compiler, one more caller
    // elsewhere stops this being inlined and slows every program by about 10%.
    #[inline(always)]
    pub(crate) fn read(&self, n: &str) -> Option<&Binding> {
        self.scopes[self.base..]
            .iter()
            .rev()
            .flat_map(|s| s.iter().rev())
            .find(|(k, _)| k.as_ref() == n)
            .map(|(_, v)| v)
    }
    // Outside the hot path, where a call costs less than a larger caller.
    #[inline(never)]
    pub fn peek(&self, n: &str) -> Option<&Binding> {
        self.read(n)
    }
    pub fn integer_loop(
        &mut self,
        input: &str,
        range: std::ops::Range<i64>,
        body: &Block,
    ) -> R<bool> {
        let [(line, Stmt::Set(n, e))] = body.as_slice() else {
            return Ok(false);
        };
        let n = n.as_ref();
        let Some(&(Value::Int(initial), true, _)) = self.read(n) else {
            return Ok(false);
        };
        if input == n {
            return Ok(false);
        }
        // Reduce integer sequences without allocating an expression tree or
        // dispatching a VM operation per element. Commit only on success.
        if let Expr::Binary(op, left, right) = e
            && op == "+"
            && matches!(left.as_ref(), Expr::Name(k) if k==n)
        {
            let sum = match right.as_ref() {
                Expr::Name(k) if k == input => range.clone().try_fold(initial, i64::checked_add),
                Expr::Index(a, i) if range.start >= 0 => {
                    if let Expr::Name(key) = a.as_ref()
                        && key != input
                        && let Some((Value::Array(data), _, _)) = self.read(key)
                        && let Buffer::Int(values) = data.as_ref()
                        && let Expr::Binary(rem, idx, size) = i.as_ref()
                        && rem == "%"
                        && matches!(idx.as_ref(),Expr::Name(k) if k==input)
                        && let Expr::Lit(Value::Int(period)) = size.as_ref()
                        && *period > 0
                        && *period as u64 <= values.len() as u64
                    {
                        let slice = &values[..*period as usize];
                        let offset = (range.start % period) as usize;
                        let mut iter = slice[offset..].iter().chain(slice.iter().cycle());
                        range
                            .clone()
                            .try_fold(initial, |acc, _| acc.checked_add(*iter.next()?))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(value) = sum {
                self.assign(n, Value::Int(value))
                    .map_err(|e| format!("line {line}: {e}"))?;
                return Ok(true);
            }
        }
        let ctx = Context {
            vm: self,
            input,
            acc: Some(n),
            function: None,
        };
        let Some(node) = ctx.lower(e) else {
            return Ok(false);
        };
        let mut total = initial;
        for i in range {
            match node.eval(i, total, None, 0) {
                Ok(v) => total = v,
                Err(_) => return Ok(false), // Re-run normally to preserve errors and mixed numeric semantics.
            }
        }
        self.assign(n, Value::Int(total))
            .map_err(|e| format!("line {line}: {e}"))?;
        Ok(true)
    }
}
