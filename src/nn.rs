use super::*;
use Value::{Array, F64, Int, Layer, Model, String as Text, Tensor as T, Tracked};
use std::io::{Read, Write};
use tensor::Tensor;

pub fn signature(n: &str, argc: usize) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "dense" => (&["Int", "Int"], "Layer"),
        "sigmoid" | "relu" | "tanh" | "softmax" if argc == 0 => (&[], "Layer"),
        "sigmoid" | "tanh" | "softmax" => (&["Tensor"], "Tensor"),
        "sequential" => (&["Array"], "Model"),
        "train" if argc == 3 => (&["Model", "", ""], "Float64"),
        "train" => (&["Model", "", "", "Dict"], "Float64"),
        "accuracy" => (&["", ""], "Float64"),
        "save" | "overwrite_model" => (&["Model", "String"], "Unit"),
        "load" => (&["String"], "Model"),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Dense(usize, usize),
    Relu,
    Tanh,
    Sigmoid,
    Softmax,
}
use Kind::*;
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Dense(..) => "dense",
            Relu => "relu",
            Tanh => "tanh",
            Sigmoid => "sigmoid",
            Softmax => "softmax",
        }
    }
}
struct BlockLayer {
    kind: Kind,
    params: Vec<Value>,
}
pub struct Network {
    layers: Vec<BlockLayer>,
    inputs: usize,
    outputs: usize,
    count: usize,
}
impl std::fmt::Display for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Model({} inputs, {} outputs, {} layers, {} parameters)",
            self.inputs,
            self.outputs,
            self.layers.len(),
            self.count
        )
    }
}
const LIMIT: usize = 67_108_864;
fn dense(i: usize, o: usize) -> R<Kind> {
    if i == 0
        || o == 0
        || i.checked_add(1)
            .and_then(|v| v.checked_mul(o))
            .is_none_or(|v| v > LIMIT)
    {
        return Err("invalid dense dimensions or parameter limit exceeded".into());
    }
    Ok(Dense(i, o))
}
fn validate(kinds: &[Kind]) -> R<(usize, usize, usize)> {
    let Some(Dense(inputs, _)) = kinds.first() else {
        return Err("sequential must start with dense".into());
    };
    if kinds.len() > 128 {
        return Err("maximum 128 layers".into());
    }
    let (mut width, mut count) = (*inputs, 0);
    for &kind in kinds {
        if let Dense(i, o) = kind {
            dense(i, o)?;
            if width != i {
                return Err(format!("dense expected {width} inputs, got {i}"));
            }
            count += (i + 1) * o;
            if count > LIMIT {
                return Err("model exceeds 67108864 parameters".into());
            }
            width = o;
        }
        if kind == Softmax && width < 2 {
            return Err("softmax needs at least two outputs".into());
        }
    }
    Ok((*inputs, width, count))
}
fn random(vm: &mut Vm) -> f64 {
    vm.rng = vm.rng.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = vm.rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.
}
fn create(kinds: &[Kind], mut init: impl FnMut(usize, usize, bool) -> R<Vec<f32>>) -> R<Value> {
    let (inputs, outputs, count) = validate(kinds)?;
    let mut layers = vec![];
    for &kind in kinds {
        let mut params = vec![];
        if let Dense(i, o) = kind {
            for bias in [false, true] {
                let values = init(i, o, bias)?;
                let shape = if bias { vec![o] } else { vec![i, o] };
                params.push(autograd::call(
                    "parameter",
                    &[tensor::make(shape, values)],
                    1,
                )?);
            }
        }
        layers.push(BlockLayer { kind, params });
    }
    Ok(Model(Rc::new(Network {
        layers,
        inputs,
        outputs,
        count,
    })))
}

pub fn activate(op: &str, x: &Tensor, workers: usize) -> R<Value> {
    // The values of a softmax belong together in rows.
    let width = match op {
        "softmax" => x.shape.last().copied().unwrap_or(1),
        _ => 1,
    };
    let values = x.data.as_slice();
    // SAFETY: every part has as many values as there is room for.
    let data = unsafe {
        tensor::rows(values.len() / width, width, workers, |first, out| {
            curves::fill(op, width, &values[first * width..][..out.len()], out)
        })
    };
    autograd::all_finite(&data, workers)?;
    Ok(tensor::make(x.shape.clone(), data))
}
pub fn activation_grad(op: &str, out: &Tensor, grad: &mut [f32], workers: usize) {
    match op {
        "tanh" => tensor::each(grad, &out.data, workers, |v, p| *v *= 1. - p * p),
        "sigmoid" => tensor::each(grad, &out.data, workers, |v, p| *v = *v * p * (1. - p)),
        _ => {
            let width = out.shape.last().copied().unwrap_or(1);
            for (g, y) in grad
                .chunks_exact_mut(width)
                .zip(out.data.chunks_exact(width))
            {
                let dot: f32 = g.iter().zip(y).map(|(d, p)| d * p).sum();
                tensor::each(g, y, 1, |v, p| *v = p * (*v - dot));
            }
        }
    }
}

fn matrix(v: &Value) -> R<Rc<Tensor>> {
    let value = match v {
        Value::Frame(df) => {
            let (n, k) = (df.len(), df.columns.len());
            if n == 0 || k == 0 || n.saturating_mul(k) > LIMIT {
                return Err("expected nonempty numeric DataFrame within tensor limit".into());
            }
            let mut data = Vec::with_capacity(n * k);
            for i in df.indices() {
                for (name, c) in &df.columns {
                    data.push(numeric(c, i, name)?);
                }
            }
            tensor::make(vec![n, k], data)
        }
        Array(_) => tensor::call("tensor", std::slice::from_ref(v), 1)?,
        _ => autograd::plain(v),
    };
    let T(t) = value else {
        return Err("expected Tensor, numeric Array or DataFrame".into());
    };
    autograd::finite(&t.data)?;
    match t.shape.as_slice() {
        [n] => Ok(Rc::new(Tensor {
            shape: vec![*n, 1],
            data: t.data.clone(),
        })),
        [_, _] => Ok(t),
        _ => Err("expected samples by features (rank 2)".into()),
    }
}
impl Network {
    fn forward(&self, mut x: Value, train: bool, workers: usize) -> R<Value> {
        let T(input) = &x else {
            return Err("expected input matrix".into());
        };
        if input.shape[1] != self.inputs {
            return Err(format!(
                "model expects {} input columns, got {}",
                self.inputs, input.shape[1]
            ));
        }
        for l in &self.layers {
            let op = l.kind.name();
            x = if matches!(l.kind, Dense(..)) {
                let [w, b] = l.params.as_slice() else {
                    unreachable!()
                };
                if train {
                    let z = autograd::call("matmul", &[x, w.clone()], workers)?;
                    autograd::call("+", &[z, b.clone()], workers)?
                } else {
                    let z = tensor::call("matmul", &[x, autograd::plain(w)], workers)?;
                    tensor::binary(&z, "+", &autograd::plain(b), workers)?
                }
            } else {
                autograd::call(op, &[x], workers)?
            };
        }
        Ok(x)
    }
}
fn accuracy(pred: &Tensor, y: &Tensor) -> R<Value> {
    if pred.shape != y.shape {
        return Err("accuracy requires equal shapes".into());
    }
    let k = y.shape[1];
    let class = |row: &[f32]| {
        if k == 1 {
            return usize::from(row[0] >= 0.5);
        }
        (1..k).fold(0, |i, j| if row[j] > row[i] { j } else { i })
    };
    let mut hits = 0;
    for (a, b) in pred.data.chunks_exact(k).zip(y.data.chunks_exact(k)) {
        if b.iter().any(|&v| v != 0. && v != 1.)
            || (k > 1 && b.iter().filter(|&&x| x == 1.).count() != 1)
        {
            return Err("accuracy expects binary or one-hot targets".into());
        }
        hits += usize::from(class(a) == class(b));
    }
    Ok(F64(hits as f64 / y.shape[0] as f64))
}

/// Part of a parameter with its gradient, which becomes the new value, and its moments.
struct Part<'a> {
    old: &'a [f32],
    new: &'a mut [f32],
    mean: &'a mut [f32],
    variance: &'a mut [f32],
}
impl Part<'_> {
    /// Gives the largest patterns of the gradient, the variance and the new value.
    fn step(self, rate: f32, scale: f32) -> [u32; 3] {
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2")]
            fn wide(part: Part, rate: f32, scale: f32) -> [u32; 3] {
                part.work(rate, scale)
            }
            if is_x86_feature_detected!("avx2") {
                // SAFETY: the processor has it.
                return unsafe { wide(self, rate, scale) };
            }
        }
        self.work(rate, scale)
    }
    // One loop without branches, which becomes vector instructions.
    #[inline(always)]
    fn work(self, rate: f32, scale: f32) -> [u32; 3] {
        let len = self.old.len();
        let [new, mean, variance] = [self.new, self.mean, self.variance].map(|x| &mut x[..len]);
        let mut top = [0; 3];
        for i in 0..len {
            let d = new[i];
            mean[i] = 0.9 * mean[i] + 0.1 * d;
            variance[i] = 0.999 * variance[i] + 0.001 * d * d;
            new[i] = self.old[i] - rate * mean[i] / ((variance[i] * scale).sqrt() + 1e-8);
            top[0] = autograd::pattern(d).max(top[0]);
            top[1] = autograd::pattern(variance[i]).max(top[1]);
            top[2] = autograd::pattern(new[i]).max(top[2]);
        }
        top
    }
}
#[derive(Default)]
struct Adam {
    t: u64,
    moments: autograd::Nodes<(Vec<f32>, Vec<f32>)>,
}
impl Adam {
    fn apply(&mut self, loss: &Rc<autograd::Node>, lr: f32, workers: usize) -> R<()> {
        let mut changes = autograd::gradients(loss, workers, autograd::Use::Raw)?;
        self.t += 1;
        let rate = lr / (1. - 0.9f64.powf(self.t as f64)) as f32;
        let scale = 1. / (1. - 0.999f64.powf(self.t as f64)) as f32;
        let (mut bad_gradient, mut failed) = (false, None);
        for (param, g) in &mut changes {
            let old = param.value();
            let len = old.data.len();
            let (mean, variance) = self
                .moments
                .entry(Rc::as_ptr(param))
                .or_insert_with(|| (vec![0.; len], vec![0.; len]));
            let part = Part {
                old: &old.data,
                new: &mut Rc::make_mut(&mut Rc::make_mut(g).data)[..],
                mean,
                variance,
            };
            let size = parallel::piece(len, workers);
            let top = if size >= len {
                part.step(rate, scale)
            } else {
                let parts = part.old.chunks(size).zip(part.new.chunks_mut(size));
                let moments = part.mean.chunks_mut(size);
                let moments = moments.zip(part.variance.chunks_mut(size));
                let parts = parts.zip(moments);
                let parts = parts.map(|((old, new), (mean, variance))| Part {
                    old,
                    new,
                    mean,
                    variance,
                });
                let top = std::sync::Mutex::new([0; 3]);
                parallel::jobs(parts.collect(), |part| {
                    let new = part.step(rate, scale);
                    let mut top = top.lock().unwrap();
                    *top = std::array::from_fn(|i| top[i].max(new[i]))
                });
                top.into_inner().unwrap()
            };
            let [gradient, variance, new] = top.map(|x| x < f32::INFINITY.to_bits());
            bad_gradient |= !gradient;
            if !variance {
                failed = failed.or(Some("Adam variance overflow"))
            } else if !new {
                failed = failed.or(Some("non-finite value in training"))
            }
        }
        if bad_gradient {
            return Err("non-finite value in training".into());
        }
        if let Some(e) = failed {
            return Err(e.into());
        }
        // A failed batch drops the optimizer and never installs a partial update.
        for (p, next) in changes {
            autograd::install(&p, next)
        }
        Ok(())
    }
}
// A training frame stays columnar. Build a row-major Float32 buffer for the
// current batch only, respecting filters, permutations and duplicate rows.
enum Samples<'a> {
    Frame(&'a Frame),
    Tensor(Rc<Tensor>),
}
fn numeric(c: &Buffer, i: usize, name: &str) -> R<f32> {
    let value = match c {
        Buffer::Int(v) => v[i] as f32,
        Buffer::Real(v) => v[i] as f32,
        _ => c
            .get(i)
            .unwrap()
            .num()
            .map_err(|_| format!("expected number at source row {i}, column '{name}'"))?
            as f32,
    };
    if !value.is_finite() {
        return Err(format!(
            "non-finite input at source row {i}, column '{name}'"
        ));
    }
    Ok(value)
}
impl<'a> Samples<'a> {
    fn new(v: &'a Value, width: usize) -> R<Self> {
        if let Value::Frame(df) = v {
            if df.len() == 0 || df.columns.len() != width {
                return Err(format!("expected nonempty DataFrame with {width} columns"));
            }
            // Catch invalid input before the first update. All i64 values
            // convert to finite Float32, so skip validation of those lanes.
            for (name, c) in &df.columns {
                if !matches!(c.as_ref(), Buffer::Int(_)) {
                    for i in df.indices() {
                        numeric(c, i, name)?;
                    }
                }
            }
            return Ok(Self::Frame(df));
        }
        let t = matrix(v)?;
        if t.shape[1] != width {
            return Err(format!("expected {width} columns, got {}", t.shape[1]));
        }
        Ok(Self::Tensor(t))
    }
    fn len(&self) -> usize {
        match self {
            Self::Frame(df) => df.len(),
            Self::Tensor(t) => t.shape[0],
        }
    }
    fn batch(&self, range: std::ops::Range<usize>, order: Option<&[usize]>) -> R<Value> {
        let count = range.len();
        let cols = match self {
            Self::Frame(df) => df.columns.len(),
            Self::Tensor(t) if count == self.len() && order.is_none() => return Ok(T(t.clone())),
            Self::Tensor(t) => t.shape[1],
        };
        if count.saturating_mul(cols) > LIMIT {
            return Err("batch too large, reduce batch_size".into());
        }
        if let Self::Tensor(t) = self
            && order.is_none()
        {
            let data = t.data[range.start * cols..range.end * cols].to_vec();
            return Ok(tensor::make(vec![count, cols], data));
        }
        let mut data = Vec::with_capacity(count * cols);
        for j in range {
            let idx = order.map_or(j, |o| o[j]);
            match self {
                Self::Frame(df) => {
                    let i = df.rows.as_ref().map_or(idx, |r| r.at(idx));
                    for (name, c) in &df.columns {
                        data.push(numeric(c, i, name)?)
                    }
                }
                Self::Tensor(t) => data.extend_from_slice(&t.data[idx * cols..(idx + 1) * cols]),
            }
        }
        Ok(tensor::make(vec![count, cols], data))
    }
}
fn train(net: &Network, features: &Value, labels: &Value, opts: &Fields, vm: &mut Vm) -> R<Value> {
    let x = Samples::new(features, net.inputs)?;
    let y = Samples::new(labels, net.outputs)?;
    let n = x.len();
    if y.len() != n {
        return Err("feature and target sample counts differ".into());
    }
    let (mut epochs, mut width, mut lr, mut adam, mut shuffle) =
        (100usize, 32usize, 0.01f32, true, true);
    let mut _device_scope = None;
    for (name, value) in opts.iter() {
        match (name.as_ref(), value) {
            ("epochs", Int(i)) if *i > 0 => epochs = *i as usize,
            ("batch_size", Int(i)) if *i > 0 => width = *i as usize,
            ("lr", x) => lr = x.num()? as f32,
            ("optimizer", Text(x)) if x.as_str() == "adam" || x.as_str() == "sgd" => {
                adam = x.as_str() == "adam"
            }
            ("shuffle", Value::Bool(b)) => shuffle = *b,
            ("device", Text(mode)) => _device_scope = Some(metal::scoped_device(mode)?),
            _ => return Err(format!("invalid training option '{name}'")),
        }
    }
    if !lr.is_finite() || lr <= 0. {
        return Err("lr must be finite and positive".into());
    }
    width = width.min(n);
    let mut order = (shuffle && width < n).then(|| (0..n).collect::<Vec<_>>());
    let mut state = Adam::default();
    let mut total = 0.;
    for _ in 0..epochs {
        if let Some(ids) = &mut order {
            for i in (1..n).rev() {
                let j = (random(vm) * (i + 1) as f64) as usize;
                ids.swap(i, j)
            }
        }
        total = 0.;
        for start in (0..n).step_by(width) {
            let end = (start + width).min(n);
            let input = x.batch(start..end, order.as_deref())?;
            let target = y.batch(start..end, order.as_deref())?;
            let pred = net.forward(input, true, vm.workers)?;
            let loss = autograd::call("mse", &[pred, target], vm.workers)?;
            let Tracked(root) = &loss else { unreachable!() };
            total += root.value().data[0] as f64 * (end - start) as f64;
            if adam {
                state.apply(root, lr, vm.workers)?
            } else {
                autograd::call("step", &[loss, F64(lr as f64)], vm.workers)?;
            }
        }
    }
    Ok(F64(total / n as f64))
}

// Data-only little-endian format. Validate layout and byte count before
// allocating weights. Never deserialize source code or executable objects.
const MAGIC: &[u8; 7] = b"TAI-NN\0";
const FORMAT: u8 = 1;
fn write_network(net: &Network, file: std::fs::File) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::with_capacity(65536, file);
    out.write_all(MAGIC)?;
    out.write_all(&[FORMAT])?;
    out.write_all(&(net.layers.len() as u32).to_le_bytes())?;
    for l in &net.layers {
        let (id, a, b) = match l.kind {
            Dense(i, o) => (0, i, o),
            Relu => (1, 0, 0),
            Sigmoid => (2, 0, 0),
            Tanh => (3, 0, 0),
            Softmax => (4, 0, 0),
        };
        out.write_all(&[id])?;
        out.write_all(&(a as u32).to_le_bytes())?;
        out.write_all(&(b as u32).to_le_bytes())?;
    }
    for v in net.layers.iter().flat_map(|l| &l.params) {
        let Tracked(p) = v else { unreachable!() };
        for &x in p.value().data.iter() {
            out.write_all(&x.to_le_bytes())?
        }
    }
    out.flush()?;
    out.get_ref().sync_all()
}
fn save(net: &Network, path: &str) -> R<Value> {
    allow::write(path)?;
    let target = std::path::Path::new(path);
    let tmp = target.with_file_name(format!(".tai-net-{}.tmp", std::process::id()));
    if target == tmp {
        return Err("invalid model path".into());
    }
    let file =
        std::fs::File::create_new(&tmp).map_err(|e| format!("save {path}: {}", reason(&e)))?;
    let result = write_network(net, file).and_then(|()| std::fs::hard_link(&tmp, target));
    let _ = std::fs::remove_file(tmp);
    result.map_err(|e| format!("save {path}: {}", reason(&e)))?;
    Ok(Value::Unit)
}
fn overwrite(net: &Network, path: &str) -> R<Value> {
    allow::write(path)?;
    replace_file(path, |file| {
        let new = file.try_clone()?;
        write_network(net, new)
    })?;
    Ok(Value::Unit)
}
fn read<const N: usize>(r: &mut impl Read) -> R<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b)
        .map_err(|e| format!("invalid model: {e}"))?;
    Ok(b)
}
fn load(path: &str) -> R<Value> {
    allow::read(path)?;
    let f = std::fs::File::open(path).map_err(|e| format!("load {path}: {}", reason(&e)))?;
    let meta = f.metadata().map_err(|e| e.to_string())?;
    let mut r = std::io::BufReader::with_capacity(65536, f);
    if !meta.is_file() || &read::<7>(&mut r)? != MAGIC {
        return Err(format!("{path} is not a Tai model file"));
    }
    let [format] = read(&mut r)?;
    if format != FORMAT {
        return Err(format!(
            "{path} has model format {format}, this Tai reads format {FORMAT}. Use a newer Tai"
        ));
    }
    let n = u32::from_le_bytes(read(&mut r)?) as usize;
    if !(1..=128).contains(&n) {
        return Err("invalid layer count".into());
    }
    let mut kinds = Vec::with_capacity(n);
    for _ in 0..n {
        let [id] = read(&mut r)?;
        let a = u32::from_le_bytes(read(&mut r)?) as usize;
        let b = u32::from_le_bytes(read(&mut r)?) as usize;
        kinds.push(match (id, a, b) {
            (0, i, o) => dense(i, o)?,
            (1, 0, 0) => Relu,
            (2, 0, 0) => Sigmoid,
            (3, 0, 0) => Tanh,
            (4, 0, 0) => Softmax,
            _ => return Err("invalid layer".into()),
        });
    }
    let (_, _, count) = validate(&kinds)?;
    if meta.len() != (12 + 9 * n + 4 * count) as u64 {
        return Err("invalid model length".into());
    }
    create(&kinds, |i, o, bias| {
        let len = if bias { o } else { i * o };
        let mut v = Vec::with_capacity(len);
        for _ in 0..len {
            v.push(f32::from_le_bytes(read(&mut r)?))
        }
        Ok(v)
    })
}

pub fn call(name: &str, args: &[Value], vm: &mut Vm) -> R<Value> {
    match (name, args) {
        ("dense", [Int(i), Int(o)]) if *i > 0 && *o > 0 => {
            Ok(Layer(Rc::new(dense(*i as usize, *o as usize)?)))
        }
        ("relu", []) => Ok(Layer(Rc::new(Relu))),
        ("tanh", []) => Ok(Layer(Rc::new(Tanh))),
        ("sigmoid", []) => Ok(Layer(Rc::new(Sigmoid))),
        ("softmax", []) => Ok(Layer(Rc::new(Softmax))),
        ("tanh" | "sigmoid" | "softmax", [_]) => autograd::call(name, args, vm.workers),
        ("sequential", [Array(list)]) => {
            if list.len() > 128 {
                return Err("maximum 128 layers".into());
            }
            let kinds = list
                .iter()
                .map(|v| {
                    if let Layer(k) = v {
                        Ok(*k)
                    } else {
                        Err("expected Layer".to_string())
                    }
                })
                .collect::<R<Vec<_>>>()?;
            create(&kinds, |i, o, bias| {
                if bias {
                    return Ok(vec![0.; o]);
                }
                let scale = (6. / (i + o) as f64).sqrt();
                Ok((0..i * o)
                    .map(|_| ((random(vm) * 2. - 1.) * scale) as f32)
                    .collect())
            })
        }
        ("train", [Model(m), x, y]) => train(m, x, y, &Fields::new(), vm),
        ("train", [Model(m), x, y, Value::Dict(opts)]) => train(m, x, y, opts, vm),
        ("predict", [Model(m), x]) => m.forward(T(matrix(x)?), false, vm.workers),
        ("accuracy", [a, b]) => accuracy(matrix(a)?.as_ref(), matrix(b)?.as_ref()),
        ("save", [Model(m), Text(path)]) => save(m, path),
        ("overwrite_model", [Model(m), Text(path)]) => overwrite(m, path),
        ("load", [Text(path)]) => load(path),
        _ => Err(format!("invalid arguments for {name}")),
    }
}
