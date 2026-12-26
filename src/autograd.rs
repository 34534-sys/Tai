// Reverse-mode differentiation. Only parameter-dependent expressions record
// edges. Edges point to older nodes, so dropping a loss releases its graph.
use super::*;
use Value::{Tensor as T, Tracked as G};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use tensor::Tensor;

/// Addresses are different numbers already.
#[derive(Default)]
pub struct Address(u64);
impl std::hash::Hasher for Address {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only for addresses")
    }
    fn write_usize(&mut self, x: usize) {
        self.0 = (x as u64 >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }
}
/// What belongs to a node.
pub type Nodes<T> = HashMap<*const Node, T, std::hash::BuildHasherDefault<Address>>;
struct Input {
    value: Rc<Tensor>,
    parent: Option<Rc<Node>>,
    version: u64,
}
pub struct Node {
    data: RefCell<Rc<Tensor>>,
    op: String,
    /// How a layer for pictures goes backward.
    back: Option<layers::Back>,
    inputs: Vec<Input>,
    depth: usize,
    version: Cell<u64>,
    gradient: RefCell<Option<Rc<Tensor>>>,
}
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.value() == other.value()
    }
}
impl Node {
    pub fn value(&self) -> Rc<Tensor> {
        self.data.borrow().clone()
    }
    fn create(
        data: Rc<Tensor>,
        op: &str,
        back: Option<layers::Back>,
        inputs: Vec<Input>,
    ) -> R<Value> {
        let depth = inputs
            .iter()
            .filter_map(|x| x.parent.as_ref().map(|p| p.depth + 1))
            .max()
            .unwrap_or(0);
        if depth > 1024 {
            return Err("gradient graph too deep, detach between steps".into());
        }
        Ok(G(Rc::new(Self {
            data: RefCell::new(data),
            op: op.into(),
            back,
            inputs,
            depth,
            version: Cell::new(0),
            gradient: RefCell::new(None),
        })))
    }
}
pub(super) fn plain(v: &Value) -> Value {
    match v {
        G(node) => T(node.value()),
        _ => v.clone(),
    }
}
fn scalar(x: f32) -> Rc<Tensor> {
    Rc::new(Tensor {
        shape: vec![],
        data: Rc::new(vec![x].into()),
    })
}
fn as_tensor(v: &Value) -> R<Rc<Tensor>> {
    match v {
        T(x) => Ok(x.clone()),
        G(x) => Ok(x.value()),
        _ => Ok(scalar(v.num()? as f32)),
    }
}
/// Without its sign bit, infinity is the smallest pattern that is not a finite number. So
/// the largest pattern tells whether all are.
pub(super) fn pattern(x: f32) -> u32 {
    x.to_bits() & 0x7fff_ffff
}
pub(super) fn finite(data: &[f32]) -> R<()> {
    all_finite(data, 1)
}
pub(super) fn all_finite(data: &[f32], workers: usize) -> R<()> {
    let bad = f32::INFINITY.to_bits();
    let test = |part: &[f32]| {
        let largest = |b: &[f32]| b.iter().fold(0, |top, x| pattern(*x).max(top));
        part.chunks(1024).all(|b| largest(b) < bad)
    };
    let size = parallel::piece(data.len(), workers);
    let ok = if size >= data.len() {
        test(data)
    } else {
        let failed = std::sync::atomic::AtomicBool::new(false);
        parallel::jobs(data.chunks(size).collect(), |part| {
            if !test(part) {
                failed.store(true, std::sync::atomic::Ordering::Relaxed)
            }
        });
        !failed.into_inner()
    };
    if ok {
        Ok(())
    } else {
        Err("non-finite value in training".into())
    }
}
fn leaf(v: &Value) -> R<&Node> {
    if let G(p) = v
        && p.inputs.is_empty()
    {
        return Ok(p);
    }
    Err("expected a trainable parameter".into())
}
fn learning_rate(rate: &Value) -> R<f32> {
    let lr = rate.num()? as f32;
    if !lr.is_finite() || lr <= 0. {
        return Err("learning rate must be finite and positive".into());
    }
    Ok(lr)
}
/// The value after a step. It is not finite if the gradient was not.
fn next(p: &Node, mut g: Rc<Tensor>, rate: f32, workers: usize) -> R<Rc<Tensor>> {
    let x = p.value();
    // Reuse the gradient allocation unless a user kept a snapshot.
    let data = Rc::make_mut(&mut Rc::make_mut(&mut g).data);
    tensor::each(data, &x.data, workers, |b, a| *b = a - rate * *b);
    all_finite(data, workers)?;
    Ok(g)
}
pub(super) fn install(p: &Node, new: Rc<Tensor>) {
    p.data.replace(new);
    p.version.set(p.version.get() + 1);
    p.gradient.take();
}
pub fn call(op: &str, args: &[Value], workers: usize) -> R<Value> {
    match (op, args) {
        ("parameter", [v]) => {
            let x = match v {
                Value::Array(_) => as_tensor(&tensor::call("tensor", args, workers)?)?,
                _ => as_tensor(v)?,
            };
            finite(&x.data)?;
            return Node::create(x, op, None, vec![]);
        }
        ("detach", [v]) => return Ok(T(as_tensor(v)?)),
        ("backward", [G(root)]) => {
            backward(root, workers, None)?;
            return Ok(Value::Unit);
        }
        ("step", [G(root), rate]) => {
            let before = root.value().data[0];
            backward(root, workers, Some(learning_rate(rate)?))?;
            return Ok(Value::F64(before as f64));
        }
        ("backward" | "step", _) => return Err("loss has no gradient graph".into()),
        ("grad", [v]) => {
            return Ok(T(leaf(v)?
                .gradient
                .borrow()
                .clone()
                .ok_or("no gradient, run backward first")?));
        }
        ("zero_grad", [v]) => {
            leaf(v)?.gradient.take();
            return Ok(Value::Unit);
        }
        ("update", [v, rate]) => {
            let p = leaf(v)?;
            let lr = learning_rate(rate)?;
            let g = p
                .gradient
                .borrow()
                .clone()
                .ok_or("no gradient, run backward first")?;
            install(p, next(p, g, lr, workers)?);
            return Ok(Value::Unit);
        }
        _ => (),
    }
    let raw: Vec<_> = args.iter().map(plain).collect();
    let out = match (op, raw.as_slice()) {
        ("+" | "-" | "*" | "/" | "==" | "!=", [a, b]) => tensor::binary(a, op, b, workers)?,
        ("tensor_mean" | "tensor_sum", [T(a)]) => {
            let s: f64 = a.data.iter().map(|&x| x as f64).sum();
            T(scalar(
                (if op == "tensor_mean" {
                    s / a.data.len() as f64
                } else {
                    s
                }) as f32,
            ))
        }
        ("tanh" | "sigmoid" | "softmax", [T(a)]) => nn::activate(op, a, workers)?,
        ("mse", [T(a), T(b)]) => {
            if a.shape != b.shape {
                return Err("mse requires equal shapes".into());
            }
            let total: f64 = a
                .data
                .iter()
                .zip(b.data.iter())
                .map(|(&x, &y)| {
                    let d = x as f64 - y as f64;
                    d * d
                })
                .sum();
            T(scalar((total / a.data.len() as f64) as f32))
        }
        _ => tensor::call(op, &raw, workers)?,
    };
    let T(data) = out else { return Ok(out) };
    if !args.iter().any(|x| matches!(x, G(_))) {
        return Ok(T(data));
    }
    let inputs = &args[..if op == "reshape" { 1 } else { args.len() }];
    Node::create(data, op, None, edges(inputs)?)
}
fn edges(args: &[Value]) -> R<Vec<Input>> {
    let input = |x: &Value| {
        let parent = if let G(p) = x { Some(p.clone()) } else { None };
        let version = parent.as_ref().map_or(0, |p| p.version.get());
        Ok(Input {
            value: as_tensor(x)?,
            parent,
            version,
        })
    };
    args.iter().map(input).collect()
}
/// What a layer made of its inputs, with the way back when one of them can change.
pub(super) fn layer(out: Value, op: &str, inputs: &[Value], back: layers::Back) -> R<Value> {
    match out {
        T(data) if inputs.iter().any(|x| matches!(x, G(_))) => {
            Node::create(data, op, Some(back), edges(inputs)?)
        }
        out => Ok(out),
    }
}

fn transpose(x: &Rc<Tensor>) -> R<Rc<Tensor>> {
    as_tensor(&tensor::call("transpose", &[T(x.clone())], 1)?)
}
fn view(x: &Rc<Tensor>, shape: Vec<usize>) -> Rc<Tensor> {
    Rc::new(Tensor {
        shape,
        data: x.data.clone(),
    })
}
// Promote vectors to a row/column for the product rule. Sum duplicated
// batch axes back into the original shape after multiplying.
fn mat_grad(node: &Node, g: &Rc<Tensor>, side: usize, workers: usize) -> R<Vec<f32>> {
    let (a, b) = (&node.inputs[0].value, &node.inputs[1].value);
    if a.shape.len() == 2 && b.shape.len() == 2 {
        return match side {
            0 => tensor::gradient_product(g, b, metal::Transpose::Right, workers),
            _ => tensor::gradient_product(a, g, metal::Transpose::Left, workers),
        };
    }
    let mut shape = g.shape.clone();
    let left = if a.shape.len() == 1 {
        shape.insert(shape.len() - usize::from(b.shape.len() > 1), 1);
        view(a, vec![1, a.shape[0]])
    } else {
        a.clone()
    };
    let right = if b.shape.len() == 1 {
        shape.push(1);
        view(b, vec![b.shape[0], 1])
    } else {
        b.clone()
    };
    let dy = view(g, shape);
    let (value, target) = if side == 0 {
        (
            tensor::product(&dy, transpose(&right)?.as_ref(), workers)?,
            left,
        )
    } else {
        (
            tensor::product(transpose(&left)?.as_ref(), &dy, workers)?,
            right,
        )
    };
    let T(t) = value else { unreachable!() };
    if t.shape == target.shape {
        return Ok(Rc::unwrap_or_clone(Rc::unwrap_or_clone(t).data).into_vec());
    }
    let mut out = vec![0.; target.data.len()];
    for (i, &d) in t.data.iter().enumerate() {
        out[tensor::index(i, &target.shape, &t.shape)] += d;
    }
    Ok(out)
}
fn derivative(node: &Node, g: &Rc<Tensor>, side: usize, workers: usize) -> R<Vec<f32>> {
    let a = &node.inputs[0].value;
    let dy = g.data.as_slice();
    let op = node.op.as_str();
    match op {
        "matmul" => return mat_grad(node, g, side, workers),
        "transpose" => return Ok(transpose(g)?.data.to_vec()),
        "tensor_mean" => return Ok(vec![dy[0] / a.data.len() as f32; a.data.len()]),
        "tensor_sum" => return Ok(vec![dy[0]; a.data.len()]),
        "mse" => {
            let scale = (if side == 0 { 2. } else { -2. }) * dy[0] as f64 / a.data.len() as f64;
            return Ok(a
                .data
                .iter()
                .zip(node.inputs[1].value.data.iter())
                .map(|(&x, &y)| ((x as f64 - y as f64) * scale) as f32)
                .collect());
        }
        "+" | "-" | "*" | "/" => (),
        _ => return Err(format!("no derivative for {op}")),
    }
    let b = &node.inputs[1].value;
    let mut out = vec![0.; node.inputs[side].value.data.len()];
    for (i, &d) in dy.iter().enumerate() {
        let j = tensor::index(i, &a.shape, &g.shape);
        let k = tensor::index(i, &b.shape, &g.shape);
        let (x, y) = (a.data[j], b.data[k]);
        out[if side == 0 { j } else { k }] += match (op, side) {
            ("+", _) | ("-", 0) => d,
            ("-", _) => -d,
            ("*", 0) => d * y,
            ("*", _) => d * x,
            ("/", 0) => d / y,
            _ => -d * (x / y) / y,
        }
    }
    Ok(out)
}

// Pending buffers belong to this reverse pass, never to a parameter or saved tensor.
// Each comes with whether it is known to be finite.
type Pending = Nodes<(Vec<f32>, bool)>;
fn accumulate(pending: &mut Pending, parent: &Rc<Node>, dx: Vec<f32>, known: bool, workers: usize) {
    use std::collections::hash_map::Entry;
    match pending.entry(Rc::as_ptr(parent)) {
        Entry::Vacant(slot) => {
            slot.insert((dx, known));
        }
        Entry::Occupied(mut slot) => {
            let (sum, known) = slot.get_mut();
            debug_assert_eq!(sum.len(), dx.len());
            tensor::each(sum, &dx, workers, |x, y| *x += y);
            *known = false
        }
    }
}
// Reduce a broadcast bias in source order, then pass the original buffer
// to the other input. Arbitrary singleton axes still use derivative().
fn add_grad(node: &Node, mut data: Vec<f32>, pending: &mut Pending, workers: usize) {
    // Defer the last matching edge so x-x still accumulates left to right.
    let movable = node
        .inputs
        .iter()
        .rposition(|input| input.parent.is_some() && input.value.data.len() == data.len());
    let mut transfer = None;
    for (side, input) in node.inputs.iter().enumerate() {
        let Some(parent) = &input.parent else {
            continue;
        };
        let neg = side == 1 && node.op == "-";
        let width = input.value.data.len();
        if Some(side) == movable {
            transfer = Some((parent, neg));
            continue;
        }
        let mut reduced = vec![0.; width];
        for row in data.chunks_exact(width) {
            tensor::each(&mut reduced, row, 1, |dst, d| {
                *dst += if neg { -d } else { d }
            });
        }
        accumulate(pending, parent, reduced, false, workers);
    }
    if let Some((parent, neg)) = transfer {
        if neg {
            for d in &mut data {
                *d = 0.0 - *d;
            }
        }
        accumulate(pending, parent, data, true, workers);
    }
}

type Changes = Vec<(Rc<Node>, Rc<Tensor>)>;
/// What to do with the gradient of a parameter.
#[derive(Clone, Copy)]
pub(super) enum Use {
    /// It must be finite.
    Keep,
    /// Gives the value after a step of this size instead.
    Step(f32),
    /// Whoever gets it looks whether it is finite.
    Raw,
}
pub(super) fn gradients(root: &Rc<Node>, workers: usize, what: Use) -> R<Changes> {
    if root.value().data.len() != 1 {
        return Err("backward requires a scalar loss".into());
    }
    let mut order = Vec::new();
    let mut seen = Nodes::with_capacity_and_hasher(32, Default::default());
    let mut stack = vec![(root.clone(), false)];
    while let Some((node, known)) = stack.pop() {
        if seen.insert(Rc::as_ptr(&node), ()).is_some() {
            continue;
        }
        let op = node.op.as_str();
        // Parameters were looked at when they got their value. The others here are finite
        // if what they are made of is.
        let safe = matches!(
            op,
            "parameter" | "relu" | "reshape" | "transpose" | "sigmoid" | "tanh" | "softmax"
        );
        if !safe && !known {
            all_finite(&node.value().data, workers)?;
        }
        // Whatever is not finite in a part of a sum also shows in the sum.
        let known = matches!(op, "+" | "-");
        for input in &node.inputs {
            if let Some(parent) = &input.parent {
                if parent.version.get() != input.version {
                    return Err("stale graph, recompute loss after update".into());
                }
                stack.push((parent.clone(), known));
            }
        }
        order.push(node)
    }
    order.sort_unstable_by_key(|p| std::cmp::Reverse(p.depth));
    let mut pending = Pending::with_capacity_and_hasher(32, Default::default());
    pending.insert(Rc::as_ptr(root), (vec![1f32], true));
    let mut commit = vec![];
    for node in order {
        let (mut data, known) = pending
            .remove(&Rc::as_ptr(&node))
            .ok_or("missing gradient")?;
        if !known && (!node.inputs.is_empty() || matches!(what, Use::Keep)) {
            all_finite(&data, workers)?;
        }
        match node.op.as_str() {
            "reshape" | "sigmoid" | "tanh" | "softmax" | "relu" => {
                let input = &node.inputs[0];
                let parent = input.parent.as_ref().ok_or("missing unary parent")?;
                match node.op.as_str() {
                    "reshape" => (),
                    "relu" => {
                        tensor::each(&mut data, &input.value.data, workers, |d, x| {
                            *d = if x <= 0. { 0. } else { *d }
                        });
                    }
                    op => nn::activation_grad(op, &node.value(), &mut data, workers),
                }
                let known = node.op != "softmax";
                accumulate(&mut pending, parent, data, known, workers);
                continue;
            }
            "+" | "-"
                if node
                    .inputs
                    .iter()
                    .all(|input| node.value().shape.ends_with(&input.value.shape)) =>
            {
                add_grad(&node, data, &mut pending, workers);
                continue;
            }
            _ => (),
        }
        let grad = Rc::new(Tensor {
            shape: node.value().shape.clone(),
            data: Rc::new(data.into()),
        });
        if node.inputs.is_empty() {
            let data = match what {
                Use::Step(rate) => next(&node, grad, rate, workers)?,
                Use::Keep | Use::Raw => grad,
            };
            commit.push((node, data));
            continue;
        }
        for (side, input) in node.inputs.iter().enumerate() {
            let Some(parent) = &input.parent else {
                continue;
            };
            let dx = match &node.back {
                Some(back) => {
                    let inputs: Vec<_> = node.inputs.iter().map(|x| &*x.value).collect();
                    layers::derivative(back, &inputs, &grad, side, workers)?
                }
                None => derivative(&node, &grad, side, workers)?,
            };
            accumulate(&mut pending, parent, dx, false, workers);
        }
    }
    Ok(commit)
}
fn backward(root: &Rc<Node>, workers: usize, rate: Option<f32>) -> R<()> {
    let commit = gradients(root, workers, rate.map_or(Use::Keep, Use::Step))?;
    // A failed reverse pass never leaves partially updated parameters.
    for (p, grad) in commit {
        if rate.is_some() {
            install(&p, grad)
        } else {
            p.gradient.replace(Some(grad));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph_releases_saved_values() {
        let param = call("parameter", &[Value::F64(2.)], 0).unwrap();
        let G(p) = &param else { panic!() };
        let old = Rc::downgrade(&p.value());
        let loss = call("*", &[param.clone(), param.clone()], 0).unwrap();
        let G(node) = &loss else { panic!() };
        let graph = Rc::downgrade(node);
        let step = call("step", &[loss, Value::F64(0.25)], 0).unwrap();
        assert!(step == Value::F64(4.));
        assert!(param == T(scalar(1.)));
        assert!(graph.upgrade().is_none());
        assert!(old.upgrade().is_none());
        assert!(p.gradient.borrow().is_none());
    }
    #[test]
    fn failed_step_leaves_both_parameters_unchanged() {
        let a = call("parameter", &[Value::Int(0)], 0).unwrap();
        let b = call("parameter", &[Value::Int(0)], 0).unwrap();
        let term = call("*", &[b.clone(), Value::F64(1e30)], 0).unwrap();
        let loss = call("+", &[a.clone(), term], 0).unwrap();
        assert!(call("step", &[loss, Value::F64(1e20)], 0).is_err());
        for p in [a, b] {
            assert!(p == T(scalar(0.)));
            assert_eq!(leaf(&p).unwrap().version.get(), 0)
        }
    }
}
