// Layers for pictures. Their values are tensors of [pictures, channels, rows, columns], and
// what a layer needs to go backward stays in the graph of `autograd`.
use super::*;
use tensor::Tensor;

/// Where the squares of a layer lie on a picture.
#[derive(Clone, Copy, PartialEq)]
pub struct Window {
    pub size: usize,
    pub stride: usize,
    pub padding: usize,
}
impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            size,
            stride,
            padding,
        } = self;
        write!(f, "size {size}, stride {stride}, padding {padding}")
    }
}
impl Window {
    /// How many of them are in a line of so many values.
    fn count(self, n: usize) -> R<usize> {
        let room = n + 2 * self.padding;
        if self.size > room {
            return Err(format!(
                "the picture has {n} rows or columns, too few for a square of {}",
                self.size
            ));
        }
        Ok((room - self.size) / self.stride + 1)
    }
    /// The squares, from the first to before the last, whose value `k` lies in the picture.
    fn inside(self, k: usize, n: usize, count: usize) -> std::ops::Range<usize> {
        let first = self.padding.saturating_sub(k).div_ceil(self.stride);
        let end = (n + self.padding).saturating_sub(k).div_ceil(self.stride);
        first.min(count)..end.min(count)
    }
}
/// Added to a variance, so that nothing is divided by 0.
pub const SMALL: f64 = 1e-5;
/// What a layer keeps to go backward.
pub enum Back {
    Conv(Window),
    /// The place that each value came from.
    Pool(Vec<u32>),
    Norm(Norm),
    Drop(Vec<f32>),
}
pub struct Norm {
    /// The input with a mean of 0 and a deviation of 1.
    plain: Vec<f32>,
    /// One divided by the deviation, for each channel.
    inverse: Vec<f32>,
    /// Whether the mean and the deviation come from the input itself.
    own: bool,
}
/// Means and variances of the channels.
pub type Statistics = (Vec<f32>, Vec<f32>);

pub fn picture(x: &Tensor, layer: &str) -> R<[usize; 4]> {
    x.shape.as_slice().try_into().map_err(|_| {
        format!(
            "{layer} needs pictures of [count, channels, rows, columns], got {:?}",
            x.shape
        )
    })
}
/// Runs `task` for each part of `width` values, on several cores when `work` is worth it.
fn parts(
    out: &mut [f32],
    width: usize,
    work: usize,
    workers: usize,
    task: impl Fn(usize, &mut [f32]) + Sync,
) {
    let workers = if work < 1 << 17 {
        1
    } else {
        parallel::limit(workers)
    };
    let all: Vec<_> = out.chunks_mut(width).enumerate().collect();
    parallel::share(all, workers, |(i, part)| task(i, part))
}
/// The lines of a kernel that meet a picture: calls `line` with where the values of the kernel,
/// the input and the output start, and with how many squares there are in the line.
struct Lines {
    window: Window,
    input: [usize; 2],
    output: [usize; 2],
}
impl Lines {
    fn each(&self, mut line: impl FnMut(usize, usize, usize, usize)) {
        let ([rows, columns], [high, wide], w) = (self.input, self.output, self.window);
        for ky in 0..w.size {
            let down = w.inside(ky, rows, high);
            for kx in 0..w.size {
                let across = w.inside(kx, columns, wide);
                if across.is_empty() {
                    continue;
                }
                let x = across.start * w.stride + kx - w.padding;
                for oy in down.clone() {
                    let y = oy * w.stride + ky - w.padding;
                    line(
                        ky * w.size + kx,
                        y * columns + x,
                        oy * wide + across.start,
                        across.len(),
                    );
                }
            }
        }
    }
}
/// `x` has the pictures, `w` the kernels as [outputs, inputs, size, size], `b` one number for
/// each output.
pub fn conv(x: &Tensor, w: &Tensor, b: &Tensor, window: Window, workers: usize) -> R<Value> {
    let [count, channels, rows, columns] = picture(x, "conv")?;
    let [outputs, inputs, size, _] = picture(w, "conv")?;
    if channels != inputs {
        return Err(format!("conv expected {inputs} channels, got {channels}"));
    }
    // Cores share numbers, not tensors.
    let (xs, ws, bs) = (x.data.as_slice(), w.data.as_slice(), b.data.as_slice());
    let (high, wide) = (window.count(rows)?, window.count(columns)?);
    let shape = vec![count, outputs, high, wide];
    let len = tensor::size(&shape)?;
    let (plane, kernel) = (rows * columns, size * size);
    let lines = Lines {
        window,
        input: [rows, columns],
        output: [high, wide],
    };
    let mut out = vec![0.; len];
    let work = len.saturating_mul(inputs * kernel);
    parts(&mut out, high * wide, work, workers, |i, out| {
        let (n, o) = (i / outputs, i % outputs);
        out.fill(bs[o]);
        for c in 0..inputs {
            let x = &xs[(n * inputs + c) * plane..][..plane];
            let w = &ws[(o * inputs + c) * kernel..][..kernel];
            lines.each(|k, from, to, many| {
                let (w, out) = (w[k], &mut out[to..][..many]);
                if window.stride == 1 {
                    for (out, x) in out.iter_mut().zip(&x[from..][..many]) {
                        *out += w * x
                    }
                } else {
                    for (out, x) in out.iter_mut().zip(x[from..].iter().step_by(window.stride)) {
                        *out += w * x
                    }
                }
            });
        }
    });
    Ok(tensor::make(shape, out))
}
fn conv_back(
    window: Window,
    x: &Tensor,
    w: &Tensor,
    g: &Tensor,
    side: usize,
    workers: usize,
) -> R<Vec<f32>> {
    let [count, inputs, rows, columns] = picture(x, "conv")?;
    let [_, outputs, high, wide] = picture(g, "conv")?;
    let (plane, kernel, square) = (rows * columns, window.size * window.size, high * wide);
    let lines = Lines {
        window,
        input: [rows, columns],
        output: [high, wide],
    };
    let work = g.data.len().saturating_mul(inputs * kernel);
    let (xs, ws, gs) = (x.data.as_slice(), w.data.as_slice(), g.data.as_slice());
    let grad = |n: usize, o: usize| &gs[(n * outputs + o) * square..][..square];
    let mut out;
    match side {
        0 => {
            out = vec![0.; x.data.len()];
            parts(&mut out, plane, work, workers, |i, out| {
                let (n, c) = (i / inputs, i % inputs);
                for o in 0..outputs {
                    let (g, w) = (grad(n, o), &ws[(o * inputs + c) * kernel..][..kernel]);
                    lines.each(|k, from, to, many| {
                        let (w, g) = (w[k], &g[to..][..many]);
                        if window.stride == 1 {
                            for (out, g) in out[from..][..many].iter_mut().zip(g) {
                                *out += w * g
                            }
                        } else {
                            for (out, g) in out[from..].iter_mut().step_by(window.stride).zip(g) {
                                *out += w * g
                            }
                        }
                    });
                }
            });
        }
        1 => {
            out = vec![0.; w.data.len()];
            parts(&mut out, kernel, work, workers, |i, out| {
                let (o, c) = (i / inputs, i % inputs);
                let mut sums = vec![0f64; kernel];
                for n in 0..count {
                    let (g, x) = (grad(n, o), &xs[(n * inputs + c) * plane..][..plane]);
                    lines.each(|k, from, to, many| {
                        let x = x[from..].iter().step_by(window.stride);
                        let line: f32 = x.zip(&g[to..][..many]).map(|(x, g)| x * g).sum();
                        sums[k] += line as f64
                    });
                }
                for (out, sum) in out.iter_mut().zip(sums) {
                    *out = sum as f32
                }
            });
        }
        _ => {
            let sum = |n, o| grad(n, o).iter().map(|&x| x as f64).sum::<f64>();
            out = (0..outputs)
                .map(|o| (0..count).map(|n| sum(n, o)).sum::<f64>() as f32)
                .collect();
        }
    }
    Ok(out)
}
/// The largest value of each square. The first one counts when several are as large.
pub fn pool(x: &Tensor, window: Window) -> R<(Value, Back)> {
    let [count, channels, rows, columns] = picture(x, "max_pool")?;
    let (high, wide) = (window.count(rows)?, window.count(columns)?);
    let shape = vec![count, channels, high, wide];
    let len = tensor::size(&shape)?;
    // The part of a square that lies in the picture. Padding never counts.
    let part = |i: usize, n: usize| {
        let first = i * window.stride;
        first.saturating_sub(window.padding)..(first + window.size - window.padding).min(n)
    };
    let (mut out, mut from) = (Vec::with_capacity(len), Vec::with_capacity(len));
    for start in (0..x.data.len()).step_by(rows * columns) {
        for oy in 0..high {
            for ox in 0..wide {
                let (down, across) = (part(oy, rows), part(ox, columns));
                let mut best = start + down.start * columns + across.start;
                for y in down {
                    let row = start + y * columns;
                    for i in row + across.start..row + across.end {
                        if x.data[i] > x.data[best] {
                            best = i
                        }
                    }
                }
                out.push(x.data[best]);
                from.push(best as u32)
            }
        }
    }
    Ok((tensor::make(shape, out), Back::Pool(from)))
}
/// How many channels there are, and how many values belong together in each.
fn channels(x: &Tensor, wanted: usize) -> R<(usize, usize)> {
    match x.shape.as_slice() {
        [_, c, rest @ ..] if matches!(rest.len(), 0 | 2) && *c == wanted => {
            Ok((*c, rest.iter().product()))
        }
        shape => Err(format!(
            "batch_norm({wanted}) cannot take a Tensor of {shape:?}"
        )),
    }
}
/// Mean and variance of each channel, or `None` when there is only one value in each.
pub fn statistics(x: &Tensor, wanted: usize) -> R<Option<(Statistics, Statistics)>> {
    let (c, plane) = channels(x, wanted)?;
    let many = x.data.len() / c;
    if many < 2 {
        return Ok(None);
    }
    let sums = |f: &dyn Fn(usize, f64) -> f64| {
        let mut out = vec![0f64; c];
        for (i, part) in x.data.chunks_exact(plane).enumerate() {
            out[i % c] += part.iter().map(|&x| f(i % c, x as f64)).sum::<f64>()
        }
        out
    };
    let means: Vec<_> = sums(&|_, x| x).iter().map(|s| s / many as f64).collect();
    let squares = sums(&|c, x| (x - means[c]) * (x - means[c]));
    let of = |n: usize| squares.iter().map(|s| (s / n as f64) as f32).collect();
    let mean: Vec<_> = means.iter().map(|&x| x as f32).collect();
    // What stays for later is the variance that the samples tell about all others.
    Ok(Some(((mean.clone(), of(many)), (mean, of(many - 1)))))
}
/// `own` tells whether the statistics come from `x`, and `small` is added to each variance.
pub fn norm(
    x: &Tensor,
    scale: &Tensor,
    shift: &Tensor,
    (mean, variance): &Statistics,
    own: bool,
    small: f64,
) -> R<(Value, Back)> {
    let (c, plane) = channels(x, scale.data.len())?;
    let inverse: Vec<_> = variance
        .iter()
        .map(|v| (1. / (*v as f64 + small).sqrt()) as f32)
        .collect();
    let mut plain = Vec::with_capacity(x.data.len());
    let mut out = Vec::with_capacity(x.data.len());
    for (i, part) in x.data.chunks_exact(plane).enumerate() {
        let i = i % c;
        let start = plain.len();
        plain.extend(part.iter().map(|x| (x - mean[i]) * inverse[i]));
        out.extend(
            plain[start..]
                .iter()
                .map(|x| x * scale.data[i] + shift.data[i]),
        )
    }
    let back = Back::Norm(Norm {
        plain,
        inverse,
        own,
    });
    Ok((tensor::make(x.shape.clone(), out), back))
}
fn norm_back(norm: &Norm, scale: &Tensor, g: &Tensor, side: usize) -> R<Vec<f32>> {
    let (c, plane) = channels(g, scale.data.len())?;
    let all = || {
        g.data
            .chunks_exact(plane)
            .zip(norm.plain.chunks_exact(plane))
            .enumerate()
    };
    let (mut sums, mut products) = (vec![0f64; c], vec![0f64; c]);
    for (i, (g, x)) in all() {
        sums[i % c] += g.iter().map(|&g| g as f64).sum::<f64>();
        products[i % c] += g
            .iter()
            .zip(x)
            .map(|(&g, &x)| g as f64 * x as f64)
            .sum::<f64>()
    }
    let small = |all: Vec<f64>| all.into_iter().map(|x| x as f32).collect();
    match side {
        1 => return Ok(small(products)),
        2 => return Ok(small(sums)),
        _ => (),
    }
    let many = (g.data.len() / c) as f64;
    let mut out = Vec::with_capacity(g.data.len());
    for (i, (g, x)) in all() {
        let i = i % c;
        let factor = scale.data[i] as f64 * norm.inverse[i] as f64;
        let (mean, slope) = if norm.own {
            (sums[i] / many, products[i] / many)
        } else {
            (0., 0.)
        };
        out.extend(
            g.iter()
                .zip(x)
                .map(|(&g, &x)| ((g as f64 - mean - x as f64 * slope) * factor) as f32),
        )
    }
    Ok(out)
}
/// Leaves out some values and makes the others larger, so that their sum stays about the same.
pub fn drop(x: &Tensor, rate: f32, mut random: impl FnMut() -> f64) -> (Value, Back) {
    let keep = 1. / (1. - rate);
    let mask: Vec<_> = (0..x.data.len())
        .map(|_| if random() < rate as f64 { 0. } else { keep })
        .collect();
    let out = x.data.iter().zip(&mask).map(|(x, m)| x * m).collect();
    (tensor::make(x.shape.clone(), out), Back::Drop(mask))
}
/// The gradient for the input `side` of a layer.
pub fn derivative(
    back: &Back,
    inputs: &[&Tensor],
    g: &Tensor,
    side: usize,
    workers: usize,
) -> R<Vec<f32>> {
    Ok(match back {
        Back::Conv(window) => conv_back(*window, inputs[0], inputs[1], g, side, workers)?,
        Back::Pool(from) => {
            let mut out = vec![0.; inputs[0].data.len()];
            for (i, g) in from.iter().zip(g.data.iter()) {
                out[*i as usize] += g
            }
            out
        }
        Back::Norm(norm) => norm_back(norm, inputs[1], g, side)?,
        Back::Drop(mask) => g.data.iter().zip(mask).map(|(g, m)| g * m).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Value::Tensor as T;

    fn values(shape: &[usize], seed: u64) -> Tensor {
        let mut x = seed;
        let mut next = || {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((x >> 40) as f32 / (1 << 24) as f32) * 2. - 1.
        };
        let data = (0..shape.iter().product()).map(|_| next()).collect();
        let T(t) = tensor::make(shape.to_vec(), data) else {
            unreachable!()
        };
        Rc::unwrap_or_clone(t)
    }
    /// The slope of the sum of `f` times `g` at each value against what `derivative` says.
    fn slopes(inputs: &[Tensor], f: &dyn Fn(&[&Tensor]) -> (Value, Back)) {
        let all: Vec<_> = inputs.iter().collect();
        let (T(out), back) = f(&all) else { panic!() };
        let g = values(&out.shape, 99);
        let loss = |all: &[&Tensor]| {
            let (T(out), _) = f(all) else { panic!() };
            out.data
                .iter()
                .zip(g.data.iter())
                .map(|(&a, &b)| a as f64 * b as f64)
                .sum::<f64>()
        };
        for side in 0..inputs.len() {
            let found = derivative(&back, &all, &g, side, 1).unwrap();
            let top = found.iter().fold(0f32, |a, x| a.max(x.abs())) as f64;
            for i in 0..found.len() {
                let at = |step: f32| {
                    let mut moved = inputs[side].clone();
                    let mut data = moved.data.to_vec();
                    data[i] += step;
                    let by = data[i] as f64 - inputs[side].data[i] as f64;
                    moved.data = Rc::new(data.into());
                    let mut all = all.clone();
                    all[side] = &moved;
                    (loss(&all), by)
                };
                let ((high, up), (low, down)) = (at(0.004), at(-0.004));
                let slope = (high - low) / (up - down);
                let off = (slope - found[i] as f64).abs();
                assert!(
                    off <= 0.01 * top,
                    "input {side}, value {i}: {slope} is not {}",
                    found[i]
                );
            }
        }
    }
    #[test]
    fn gradients_are_the_slopes() {
        for (size, stride, padding) in [(3, 1, 0), (3, 2, 1), (2, 3, 2), (1, 1, 0), (4, 2, 3)] {
            let window = Window {
                size,
                stride,
                padding,
            };
            let inputs = [
                values(&[2, 2, 5, 4], 1),
                values(&[3, 2, size, size], 2),
                values(&[3], 3),
            ];
            slopes(&inputs, &|x| {
                (
                    conv(x[0], x[1], x[2], window, 1).unwrap(),
                    Back::Conv(window),
                )
            });
        }
        let window = Window {
            size: 2,
            stride: 1,
            padding: 0,
        };
        // Far enough apart that no step changes which one is the largest.
        let order = (0..40).map(|i| (i * 17 % 41) as f32 / 10.).collect();
        let T(apart) = tensor::make(vec![1, 2, 5, 4], order) else {
            panic!()
        };
        slopes(&[Rc::unwrap_or_clone(apart)], &|x| {
            pool(x[0], window).unwrap()
        });
        for shape in [&[4, 3, 2, 3][..], &[7, 3]] {
            let inputs = [values(shape, 4), values(&[3], 5), values(&[3], 6)];
            slopes(&inputs, &|x| {
                let (own, _) = statistics(x[0], 3).unwrap().unwrap();
                norm(x[0], x[1], x[2], &own, true, SMALL).unwrap()
            });
            let fixed = (vec![0.5, -0.5, 0.1], vec![1., 2., 0.3]);
            slopes(&inputs, &|x| {
                norm(x[0], x[1], x[2], &fixed, false, SMALL).unwrap()
            });
        }
        slopes(&[values(&[2, 6], 7)], &|x| {
            let mut i = 0;
            drop(x[0], 0.5, || {
                i += 1;
                (i % 3) as f64 / 3.
            })
        });
    }
    #[test]
    fn cores_change_nothing() {
        let window = Window {
            size: 3,
            stride: 1,
            padding: 1,
        };
        let (x, w, b) = (
            values(&[4, 3, 40, 40], 1),
            values(&[8, 3, 3, 3], 2),
            values(&[8], 3),
        );
        let one = conv(&x, &w, &b, window, 1).unwrap();
        assert!(one == conv(&x, &w, &b, window, 4).unwrap());
        let T(g) = one else { panic!() };
        for side in 0..3 {
            let back = |workers| conv_back(window, &x, &w, &g, side, workers).unwrap();
            assert_eq!(back(1), back(4));
        }
    }
}
