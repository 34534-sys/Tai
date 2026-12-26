// Models in ONNX files, for predictions. The file is data only: a graph of operations that this
// file knows, and numbers. Everything in it is checked against its size before memory is taken.
use super::*;
use Value::Tensor as T;
use layers::Window;
use std::collections::HashMap;
use tensor::Tensor;

const LARGEST: u64 = 1 << 29;
const NODES: usize = 20_000;
/// How many numbers a model may hold at once while it runs.
const MOST: usize = 1 << 29;
type Bytes<'a> = &'a [u8];

// Protocol Buffers: every field has a number and a kind, and those that are not known stay out.
enum Field<'a> {
    Number(u64),
    Real(f32),
    Part(Bytes<'a>),
    Other,
}
struct Fields<'a>(Bytes<'a>);
const CUT: &str = "the file is damaged";
impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> R<Bytes<'a>> {
        let (part, rest) = self.0.split_at_checked(n).ok_or(CUT)?;
        self.0 = rest;
        Ok(part)
    }
    fn number(&mut self) -> R<u64> {
        let mut out = 0u64;
        for shift in (0..64).step_by(7) {
            let x = self.take(1)?[0];
            out |= u64::from(x & 0x7f) << shift;
            if x < 0x80 {
                return Ok(out);
            }
        }
        Err(CUT.into())
    }
    fn read(&mut self) -> R<(u64, Field<'a>)> {
        let key = self.number()?;
        let field = match key & 7 {
            0 => Field::Number(self.number()?),
            1 => self.take(8).map(|_| Field::Other)?,
            2 => {
                let n = usize::try_from(self.number()?).map_err(|_| CUT)?;
                Field::Part(self.take(n)?)
            }
            5 => Field::Real(f32::from_le_bytes(
                self.take(4)?.try_into().map_err(|_| CUT)?,
            )),
            _ => return Err(CUT.into()),
        };
        Ok((key >> 3, field))
    }
}
impl<'a> Iterator for Fields<'a> {
    type Item = R<(u64, Field<'a>)>;
    fn next(&mut self) -> Option<Self::Item> {
        (!self.0.is_empty()).then(|| {
            let got = self.read();
            if got.is_err() {
                self.0 = &[]
            }
            got
        })
    }
}
fn text(x: Bytes) -> R<String> {
    String::from_utf8(x.to_vec()).map_err(|_| CUT.into())
}
/// Numbers one by one or many in one part.
fn whole(field: Field, out: &mut Vec<i64>) -> R<()> {
    match field {
        Field::Number(x) => out.push(x as i64),
        Field::Part(part) => {
            let mut all = Fields(part);
            while !all.0.is_empty() {
                out.push(all.number()? as i64)
            }
        }
        _ => return Err(CUT.into()),
    }
    Ok(())
}
fn real(field: Field, out: &mut Vec<f32>) -> R<()> {
    match field {
        Field::Real(x) => out.push(x),
        Field::Part(part) => out.extend(reals(part)?),
        _ => return Err(CUT.into()),
    }
    Ok(())
}
fn reals(part: Bytes) -> R<impl Iterator<Item = f32>> {
    let (all, []) = part.as_chunks::<4>() else {
        return Err(CUT.into());
    };
    Ok(all.iter().map(|x| f32::from_le_bytes(*x)))
}

/// What goes from one operation to the next.
#[derive(Clone)]
enum Data {
    Real(Rc<Tensor>),
    /// Whole numbers, such as a shape.
    Whole(Rc<Vec<i64>>),
}
fn constant(part: Bytes) -> R<(String, Data)> {
    let (mut name, mut kind, mut raw) = (String::new(), 0, None);
    let (mut dims, mut floats, mut ints) = (vec![], vec![], vec![]);
    for field in Fields(part) {
        match field? {
            (1, x) => whole(x, &mut dims)?,
            (2, Field::Number(x)) => kind = x,
            (4, x) => real(x, &mut floats)?,
            (5 | 7, x) => whole(x, &mut ints)?,
            (8, Field::Part(x)) => name = text(x)?,
            (9, Field::Part(x)) => raw = Some(x),
            (13, _) | (14, Field::Number(1..)) => {
                return Err("the numbers of the model are in another file".into());
            }
            _ => (),
        }
    }
    let shape = shape(&dims)?;
    let len = tensor::size(&shape)?;
    let data = match (kind, raw) {
        (1, raw) => {
            if let Some(raw) = raw {
                floats = reals(raw)?.collect()
            }
            if floats.len() != len {
                return Err(CUT.into());
            }
            let T(t) = tensor::make(shape, floats) else {
                unreachable!()
            };
            Data::Real(t)
        }
        (6 | 7, raw) => {
            match (kind, raw) {
                (_, None) => (),
                (6, Some(raw)) => {
                    let (all, []) = raw.as_chunks::<4>() else {
                        return Err(CUT.into());
                    };
                    ints = all.iter().map(|x| i32::from_le_bytes(*x) as i64).collect()
                }
                (_, Some(raw)) => {
                    let (all, []) = raw.as_chunks::<8>() else {
                        return Err(CUT.into());
                    };
                    ints = all.iter().map(|x| i64::from_le_bytes(*x)).collect()
                }
            }
            if ints.len() != len || dims.len() > 1 {
                return Err("the model has whole numbers where Tai expects decimals".into());
            }
            Data::Whole(Rc::new(ints))
        }
        (kind, _) => {
            return Err(format!(
                "the model has numbers of type {kind}, Tai reads Float32"
            ));
        }
    };
    Ok((name, data))
}
fn shape(dims: &[i64]) -> R<Vec<usize>> {
    let side = |x: &i64| usize::try_from(*x).map_err(|_| CUT.to_string());
    dims.iter().map(side).collect()
}

#[derive(Default)]
struct Options {
    whole: HashMap<String, Vec<i64>>,
    real: HashMap<String, f32>,
    text: HashMap<String, String>,
    value: Option<Data>,
}
impl Options {
    fn add(&mut self, part: Bytes) -> R<()> {
        let mut name = String::new();
        let (mut one, mut many, mut real, mut word) = (None, vec![], None, None);
        for field in Fields(part) {
            match field? {
                (1, Field::Part(x)) => name = text(x)?,
                (2, Field::Real(x)) => real = Some(x),
                (3, Field::Number(x)) => one = Some(x as i64),
                (4, Field::Part(x)) => word = Some(String::from_utf8_lossy(x).into_owned()),
                (5, Field::Part(x)) => self.value = Some(constant(x)?.1),
                (8, x) => whole(x, &mut many)?,
                _ => (),
            }
        }
        if let Some(x) = real {
            self.real.insert(name.clone(), x);
        }
        if let Some(x) = word {
            self.text.insert(name.clone(), x);
        }
        many.extend(one);
        self.whole.insert(name, many);
        Ok(())
    }
    fn one(&self, name: &str, other: i64) -> i64 {
        let all = self.whole.get(name);
        all.and_then(|x| x.first()).copied().unwrap_or(other)
    }
    /// The only value of a list whose values are all the same.
    fn same(&self, name: &str, other: i64) -> R<usize> {
        let all = self.whole.get(name).map_or(&[][..], |x| x);
        let first = all.first().copied().unwrap_or(other);
        if all.iter().any(|x| *x != first) {
            return Err(format!(
                "Tai needs the same {name} on all sides, got {all:?}"
            ));
        }
        usize::try_from(first).map_err(|_| CUT.into())
    }
    fn window(&self, size: usize) -> R<Window> {
        let pad = self.text.get("auto_pad").map_or("NOTSET", |x| x);
        if self.same("dilations", 1)? != 1 || !matches!(pad, "NOTSET" | "VALID") {
            return Err("Tai cannot do dilations or auto_pad".into());
        }
        let (stride, padding) = (self.same("strides", 1)?, self.same("pads", 0)?);
        if size == 0 || stride == 0 || padding >= size {
            return Err("invalid sizes".into());
        }
        Ok(Window {
            size,
            stride,
            padding,
        })
    }
}
struct Node {
    op: Op,
    name: String,
    /// Where the inputs are among all values. An input that is left out is `None`.
    inputs: Vec<Option<usize>>,
    output: usize,
    options: Options,
    /// Values that nobody needs after this.
    done: Vec<usize>,
}
macro_rules! operations {
    ($($name:ident)*) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Op { $($name),* }
        impl Op {
            fn new(name: &str) -> Option<Self> {
                match name { $(stringify!($name) => Some(Op::$name),)* _ => None }
            }
        }
    };
}
operations! {
    Add Sub Mul Div MatMul Gemm Conv MaxPool GlobalAveragePool BatchNormalization Relu Sigmoid
    Tanh Softmax Flatten Reshape Transpose Concat Identity Dropout Constant
    Shape Slice
}
pub struct Graph {
    nodes: Vec<Node>,
    constants: Vec<(usize, Data)>,
    /// How many values there are.
    values: usize,
    input: usize,
    /// The sides of the input that the file fixes.
    sides: Vec<Option<usize>>,
    output: usize,
    version: u64,
    pub count: usize,
}
#[derive(Default)]
struct Names(HashMap<String, usize>);
impl Names {
    fn at(&mut self, name: String) -> usize {
        let next = self.0.len();
        *self.0.entry(name).or_insert(next)
    }
}
/// The name of an input or an output, and its sides.
fn about(part: Bytes) -> R<(String, Vec<Option<usize>>)> {
    // The parts inside of it: type, tensor, shape.
    fn inner<'a>(part: Bytes<'a>, wanted: u64) -> R<Bytes<'a>> {
        for field in Fields(part) {
            if let (n, Field::Part(x)) = field?
                && n == wanted
            {
                return Ok(x);
            }
        }
        Ok(&[])
    }
    let name = text(inner(part, 1)?)?;
    let shape = inner(inner(inner(part, 2)?, 1)?, 2)?;
    let mut sides = vec![];
    for field in Fields(shape) {
        if let (1, Field::Part(side)) = field? {
            let mut known = None;
            for field in Fields(side) {
                if let (1, Field::Number(x)) = field? {
                    known = usize::try_from(x).ok().filter(|x| *x > 0)
                }
            }
            sides.push(known)
        }
    }
    Ok((name, sides))
}
pub fn parse(bytes: Bytes) -> R<Graph> {
    let (mut graph, mut version) = (None, 0);
    for field in Fields(bytes) {
        match field? {
            (7, Field::Part(x)) => graph = Some(x),
            (8, Field::Part(x)) => {
                let (mut own, mut number) = (true, 0);
                for field in Fields(x) {
                    match field? {
                        (1, Field::Part(domain)) => own = matches!(domain, b"" | b"ai.onnx"),
                        (2, Field::Number(x)) => number = x,
                        _ => (),
                    }
                }
                if own {
                    version = number
                }
            }
            _ => (),
        }
    }
    let graph = graph.ok_or("is not an ONNX model")?;
    if !(7..=25).contains(&version) {
        return Err(format!(
            "the model uses version {version} of ONNX, Tai reads 7 to 25"
        ));
    }
    let (mut nodes, mut constants, mut names) = (vec![], vec![], Names::default());
    let (mut inputs, mut outputs, mut strange) = (vec![], vec![], vec![]);
    let mut count = 0usize;
    for field in Fields(graph) {
        match field? {
            (1, Field::Part(x)) => {
                if nodes.len() == NODES {
                    return Err("the model has too many operations".into());
                }
                let (mut op, mut name, mut options) =
                    (String::new(), String::new(), Options::default());
                let (mut from, mut to) = (vec![], vec![]);
                for field in Fields(x) {
                    match field? {
                        (1, Field::Part(x)) => from.push(
                            (!x.is_empty())
                                .then(|| text(x).map(|x| names.at(x)))
                                .transpose()?,
                        ),
                        (2, Field::Part(x)) => to.push(names.at(text(x)?)),
                        (3, Field::Part(x)) => name = text(x)?,
                        (4, Field::Part(x)) => op = text(x)?,
                        (5, Field::Part(x)) => options.add(x)?,
                        (7, Field::Part(x)) if !matches!(x, b"" | b"ai.onnx") => {
                            op += " (not of ONNX itself)"
                        }
                        _ => (),
                    }
                }
                let output = *to.first().ok_or(CUT)?;
                match Op::new(&op) {
                    Some(op) => nodes.push(Node {
                        op,
                        name,
                        inputs: from,
                        output,
                        options,
                        done: vec![],
                    }),
                    None if strange.contains(&op) => (),
                    None => strange.push(op),
                }
            }
            (5, Field::Part(x)) => {
                let (name, data) = constant(x)?;
                if let Data::Real(t) = &data {
                    count += t.data.len()
                }
                constants.push((names.at(name), data))
            }
            (11, Field::Part(x)) => inputs.push(about(x)?),
            (12, Field::Part(x)) => outputs.push(about(x)?),
            _ => (),
        }
    }
    if !strange.is_empty() {
        return Err(format!(
            "the model needs {}, which Tai cannot do yet",
            strange.join(", ")
        ));
    }
    let mut inputs: Vec<_> = inputs
        .into_iter()
        .map(|(name, sides)| (names.at(name), sides))
        .collect();
    // Old files list the constants as inputs too.
    inputs.retain(|(at, _)| constants.iter().all(|(c, _)| c != at));
    let [(input, sides)] = inputs.as_slice() else {
        return Err(format!(
            "the model has {} inputs, Tai reads models with one",
            inputs.len()
        ));
    };
    let [(output, _)] = outputs.as_slice() else {
        return Err(format!(
            "the model has {} outputs, Tai reads models with one",
            outputs.len()
        ));
    };
    let output = names.at(output.clone());
    let mut known = vec![false; names.0.len()];
    known[*input] = true;
    for (at, _) in &constants {
        known[*at] = true
    }
    for n in &nodes {
        if n.inputs.iter().flatten().any(|i| !known[*i]) || known[n.output] {
            return Err("the operations of the model are not in order".into());
        }
        known[n.output] = true
    }
    if !known[output] {
        return Err(CUT.into());
    }
    let mut seen = vec![false; known.len()];
    seen[output] = true;
    for n in nodes.iter_mut().rev() {
        for i in n.inputs.iter().flatten().chain([&n.output]) {
            if !std::mem::replace(&mut seen[*i], true) {
                n.done.push(*i)
            }
        }
    }
    let (input, sides) = (*input, sides.clone());
    Ok(Graph {
        nodes,
        constants,
        values: known.len(),
        input,
        sides,
        output,
        version,
        count,
    })
}
pub fn load(path: &str) -> R<Graph> {
    allow::read(path)?;
    let fail = |e: std::io::Error| format!("{path}: {}", reason(&e));
    let file = std::fs::File::open(path).map_err(fail)?;
    let about = file.metadata().map_err(fail)?;
    if !about.is_file() {
        return Err(format!("{path}: is not a file"));
    }
    if about.len() > LARGEST {
        return Err(format!("{path}: the model is larger than 512 MB"));
    }
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut std::io::Read::take(file, LARGEST), &mut bytes)
        .map_err(fail)?;
    parse(&bytes).map_err(|e| format!("{path}: {e}"))
}
impl std::fmt::Display for Graph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let side = |x: &Option<usize>| x.map_or("?".into(), |x| x.to_string());
        let sides: Vec<_> = self.sides.iter().map(side).collect();
        let (nodes, count) = (self.nodes.len(), self.count);
        write!(
            f,
            "Model(ONNX, input [{}], {nodes} operations, {count} parameters)",
            sides.join(", ")
        )
    }
}
impl Graph {
    pub fn predict(&self, x: &Value, workers: usize) -> R<Value> {
        let x = match x {
            Value::Array(_) => tensor::call("tensor", std::slice::from_ref(x), 1)?,
            _ => autograd::plain(x),
        };
        let T(x) = x else {
            return Err("expected Tensor or numeric Array".into());
        };
        let fits = |(a, b): (&usize, &Option<usize>)| b.is_none_or(|b| b == *a);
        if !self.sides.is_empty()
            && (x.shape.len() != self.sides.len() || !x.shape.iter().zip(&self.sides).all(fits))
        {
            return Err(format!("{self} cannot take a Tensor of {:?}", x.shape));
        }
        let mut all = vec![None; self.values];
        for (at, data) in &self.constants {
            all[*at] = Some(data.clone())
        }
        all[self.input] = Some(Data::Real(x));
        let size = |x: &Option<Data>| match x {
            Some(Data::Real(t)) => t.data.len(),
            Some(Data::Whole(all)) => all.len(),
            None => 0,
        };
        let mut held = 0;
        for n in &self.nodes {
            let out = self.run(n, &all, workers);
            all[n.output] =
                Some(out.map_err(|e| format!("{:?} '{}' in the model: {e}", n.op, n.name))?);
            held += size(&all[n.output]);
            if held > MOST {
                return Err("the model needs more than 2 GB for its values".into());
            }
            for i in &n.done {
                held = held.saturating_sub(size(&all[*i]));
                all[*i] = None
            }
        }
        match all.swap_remove(self.output) {
            Some(Data::Real(t)) => {
                autograd::all_finite(&t.data, workers)
                    .map_err(|_| "the model gives a value that is not finite")?;
                Ok(T(t))
            }
            _ => Err("the model gives no decimals".into()),
        }
    }
    fn run(&self, n: &Node, all: &[Option<Data>], workers: usize) -> R<Data> {
        let given = |i: usize| {
            n.inputs
                .get(i)
                .copied()
                .flatten()
                .and_then(|at| all[at].as_ref())
        };
        let data = |i: usize| given(i).ok_or_else(|| "an input is missing".to_string());
        let real = |i: usize| match data(i)? {
            Data::Real(t) => Ok(t),
            Data::Whole(_) => Err("whole numbers instead of decimals".to_string()),
        };
        let value = |i: usize| real(i).map(|t| T(t.clone()));
        // An axis counts from the end when it is negative.
        let axis = |x: i64, rank: usize| {
            let x = if x < 0 { x + rank as i64 } else { x };
            usize::try_from(x)
                .ok()
                .filter(|x| *x <= rank)
                .ok_or("an axis that the values lack")
        };
        let options = &n.options;
        let out = match n.op {
            Op::Identity | Op::Dropout => return data(0).cloned(),
            Op::Shape => {
                if options.whole.contains_key("start") || options.whole.contains_key("end") {
                    return Err("Tai cannot do start or end".into());
                }
                let shape = real(0)?.shape.iter().map(|x| *x as i64);
                return Ok(Data::Whole(Rc::new(shape.collect())));
            }
            Op::Slice => return slice(data(0)?, &|i| given(i), n.inputs.len()),
            Op::Concat if matches!(data(0)?, Data::Whole(_)) => {
                let mut out = vec![];
                for i in 0..n.inputs.len() {
                    match data(i)? {
                        Data::Whole(x) => out.extend_from_slice(x),
                        Data::Real(_) => return Err("whole numbers and decimals".into()),
                    }
                }
                return Ok(Data::Whole(Rc::new(out)));
            }
            Op::Constant => return options.value.clone().ok_or_else(|| "has no Tensor".into()),
            Op::Add => tensor::binary(&value(0)?, "+", &value(1)?, workers)?,
            Op::Sub => tensor::binary(&value(0)?, "-", &value(1)?, workers)?,
            Op::Mul => tensor::binary(&value(0)?, "*", &value(1)?, workers)?,
            Op::Div => tensor::binary(&value(0)?, "/", &value(1)?, workers)?,
            Op::Relu => tensor::call("relu", &[value(0)?], workers)?,
            Op::Sigmoid => nn::activate("sigmoid", real(0)?, workers)?,
            Op::Tanh => nn::activate("tanh", real(0)?, workers)?,
            Op::MatMul => tensor::call("matmul", &[value(0)?, value(1)?], workers)?,
            Op::Softmax => {
                let x = real(0)?;
                let rank = x.shape.len();
                let axis = axis(
                    options.one("axis", if self.version < 13 { 1 } else { -1 }),
                    rank,
                )?;
                if axis + 1 != rank {
                    return Err("Tai needs the last axis".into());
                }
                nn::activate("softmax", x, workers)?
            }
            Op::Gemm => {
                let factor = |name: &str| options.real.get(name).is_none_or(|x| *x == 1.);
                if options.one("transA", 0) != 0 || !factor("alpha") || !factor("beta") {
                    return Err("Tai cannot do transA, alpha or beta".into());
                }
                let mut w = value(1)?;
                if options.one("transB", 0) != 0 {
                    w = tensor::call("transpose", &[w], workers)?
                }
                let out = tensor::call("matmul", &[value(0)?, w], workers)?;
                match given(2) {
                    Some(_) => tensor::binary(&out, "+", &value(2)?, workers)?,
                    None => out,
                }
            }
            Op::Conv => {
                let w = real(1)?;
                let &[outputs, _, high, wide] = w.shape.as_slice() else {
                    return Err("Tai needs a kernel with two sides".into());
                };
                if high != wide || options.one("group", 1) != 1 {
                    return Err("Tai needs a square kernel and one group".into());
                }
                let none = || match tensor::make(vec![outputs], vec![0.; outputs]) {
                    T(t) => t,
                    _ => unreachable!(),
                };
                let b = given(2)
                    .map(|_| real(2).cloned())
                    .transpose()?
                    .unwrap_or_else(none);
                if b.data.len() != outputs {
                    return Err(CUT.into());
                }
                layers::conv(real(0)?, w, &b, options.window(high)?, workers)?
            }
            Op::MaxPool => {
                if options.one("ceil_mode", 0) != 0 {
                    return Err("Tai cannot do ceil_mode".into());
                }
                let window = options.window(options.same("kernel_shape", 0)?)?;
                layers::pool(real(0)?, window)?.0
            }
            Op::GlobalAveragePool => {
                let x = real(0)?;
                let [count, channels, rows, columns] = layers::picture(x, "it")?;
                let mean =
                    |x: &[f32]| (x.iter().map(|x| *x as f64).sum::<f64>() / x.len() as f64) as f32;
                let out = x.data.chunks_exact(rows * columns).map(mean).collect();
                tensor::make(vec![count, channels, 1, 1], out)
            }
            Op::BatchNormalization => {
                let (scale, shift, mean, variance) = (real(1)?, real(2)?, real(3)?, real(4)?);
                let size = scale.data.len();
                if [shift, mean, variance].iter().any(|t| t.data.len() != size)
                    || options.one("training_mode", 0) != 0
                {
                    return Err(CUT.into());
                }
                let small = options.real.get("epsilon").copied().unwrap_or(1e-5);
                let known = (mean.data.to_vec(), variance.data.to_vec());
                layers::norm(real(0)?, scale, shift, &known, false, small as f64)?.0
            }
            Op::Flatten => {
                let x = real(0)?;
                let at = axis(options.one("axis", 1), x.shape.len())?;
                let (a, b) = x.shape.split_at(at);
                reshaped(x, vec![a.iter().product(), b.iter().product()])?
            }
            Op::Reshape => {
                let x = real(0)?;
                let Data::Whole(wanted) = data(1)? else {
                    return Err("a shape needs whole numbers".into());
                };
                if options.one("allowzero", 0) != 0 {
                    return Err("Tai cannot do allowzero".into());
                }
                let mut shape = vec![];
                let mut free = None;
                for (i, side) in wanted.iter().enumerate() {
                    shape.push(match side {
                        0 => *x.shape.get(i).ok_or("the shape does not fit")?,
                        -1 if free.replace(i).is_none() => 1,
                        side => usize::try_from(*side).map_err(|_| "the shape does not fit")?,
                    })
                }
                if let Some(i) = free {
                    shape[i] = x.data.len() / tensor::size(&shape)?
                }
                reshaped(x, shape)?
            }
            Op::Transpose => {
                let x = real(0)?;
                let rank = x.shape.len();
                let turned = || (0..rank as i64).rev().collect();
                let order = shape(&options.whole.get("perm").cloned().unwrap_or_else(turned))?;
                let mut sorted = order.clone();
                sorted.sort_unstable();
                if !sorted.into_iter().eq(0..rank) {
                    return Err(CUT.into());
                }
                transposed(x, &order)
            }
            Op::Concat => {
                let first = real(0)?;
                let rank = first.shape.len();
                let at = axis(options.one("axis", 0), rank)?;
                if at == rank {
                    return Err("an axis that the values lack".into());
                }
                let parts = (0..n.inputs.len()).map(real).collect::<R<Vec<_>>>()?;
                let mut shape = first.shape.clone();
                shape[at] = 0;
                for x in &parts {
                    let others = |(i, (a, b)): (usize, (&usize, &usize))| i == at || a == b;
                    if x.shape.len() != rank
                        || !x.shape.iter().zip(&first.shape).enumerate().all(others)
                    {
                        return Err("the shapes do not fit together".into());
                    }
                    shape[at] += x.shape[at]
                }
                let mut out = Vec::with_capacity(tensor::size(&shape)?);
                let width: usize = shape[at + 1..].iter().product();
                for i in 0..shape[..at].iter().product() {
                    for x in &parts {
                        let many = x.shape[at] * width;
                        out.extend_from_slice(&x.data[i * many..][..many])
                    }
                }
                tensor::make(shape, out)
            }
        };
        match out {
            T(t) => Ok(Data::Real(t)),
            _ => Err("no Tensor".into()),
        }
    }
}
/// The inputs after the values say where to start and end, on which axes and in what steps.
fn slice<'a>(x: &Data, given: &dyn Fn(usize) -> Option<&'a Data>, count: usize) -> R<Data> {
    let list = |i: usize| match given(i) {
        Some(Data::Whole(all)) => Ok(Some(all.as_slice())),
        None if i > 2 || i >= count => Ok(None),
        _ => Err("Tai needs whole numbers for the places".to_string()),
    };
    let missing = "Tai needs the places as inputs";
    let (starts, ends) = (list(1)?.ok_or(missing)?, list(2)?.ok_or(missing)?);
    let mut sides = match x {
        Data::Whole(all) => vec![all.len()],
        Data::Real(t) => t.shape.clone(),
    };
    let rank = sides.len();
    let axes: Vec<i64> = match list(3)? {
        Some(axes) => axes.to_vec(),
        None => (0..starts.len() as i64).collect(),
    };
    if starts.len() != ends.len() || starts.len() != axes.len() {
        return Err(CUT.into());
    }
    if list(4)?.is_some_and(|all| all.iter().any(|x| *x != 1)) {
        return Err("Tai needs steps of 1".into());
    }
    let mut from = vec![0; rank];
    for ((start, end), axis) in starts.iter().zip(ends).zip(axes) {
        let axis = if axis < 0 { axis + rank as i64 } else { axis };
        let axis = usize::try_from(axis)
            .ok()
            .filter(|x| *x < rank)
            .ok_or("an axis that the values lack")?;
        let side = sides[axis] as i64;
        let place = |x: i64| {
            if x < 0 {
                x.saturating_add(side).max(0)
            } else {
                x.min(side)
            }
        };
        let (start, end) = (place(*start), place(*end));
        if end <= start || from[axis] != 0 {
            return Err("nothing is left".into());
        }
        (from[axis], sides[axis]) = (start as usize, (end - start) as usize)
    }
    let t = match x {
        Data::Whole(all) => return Ok(Data::Whole(Rc::new(all[from[0]..][..sides[0]].to_vec()))),
        Data::Real(t) => t,
    };
    // Rows of the last axis stay together.
    let Some((wide, rows)) = sides.split_last() else {
        return Ok(x.clone());
    };
    let mut out = Vec::with_capacity(tensor::size(&sides)?);
    for i in 0..rows.iter().product() {
        let (mut i, mut at, mut stride) = (i, from[rank - 1], t.shape[rank - 1]);
        for axis in (0..rank - 1).rev() {
            at += (from[axis] + i % sides[axis]) * stride;
            stride *= t.shape[axis];
            i /= sides[axis]
        }
        out.extend_from_slice(&t.data[at..at + wide])
    }
    match tensor::make(sides, out) {
        T(t) => Ok(Data::Real(t)),
        _ => unreachable!(),
    }
}
fn reshaped(x: &Rc<Tensor>, shape: Vec<usize>) -> R<Value> {
    if tensor::size(&shape)? != x.data.len() {
        return Err("the shape does not fit".into());
    }
    Ok(T(Rc::new(Tensor {
        shape,
        data: x.data.clone(),
    })))
}
fn transposed(x: &Tensor, order: &[usize]) -> Value {
    let shape: Vec<_> = order.iter().map(|i| x.shape[*i]).collect();
    let stride = |i: &usize| x.shape[i + 1..].iter().product::<usize>();
    let strides: Vec<_> = order.iter().map(stride).collect();
    let (mut at, mut from) = (vec![0; shape.len()], 0);
    let mut out = Vec::with_capacity(x.data.len());
    for _ in 0..x.data.len() {
        out.push(x.data[from]);
        for i in (0..shape.len()).rev() {
            at[i] += 1;
            from += strides[i];
            if at[i] < shape[i] {
                break;
            }
            from -= strides[i] * shape[i];
            at[i] = 0
        }
    }
    tensor::make(shape, out)
}
