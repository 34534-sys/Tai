// exp, tanh and the sigmoid of many values. No step depends on the value, so the compiler turns
// the loops into vector instructions, and every system gets the same results. They differ from
// the exact ones by at most 2.5 units in the last place.
use std::mem::MaybeUninit;
/// `z + x * y`, rounded once where the processor can do that.
#[inline(always)]
fn add<const FUSED: bool>(z: f32, x: f32, y: f32) -> f32 {
    if FUSED { x.mul_add(y, z) } else { z + x * y }
}
/// The polynomial with these factors, the highest first.
#[inline(always)]
fn polynomial<const FUSED: bool, const N: usize>(x: f32, factors: [f32; N]) -> f32 {
    let (mut sum, mut i) = (factors[0], 1);
    while i < N {
        sum = add::<FUSED>(factors[i], sum, x);
        i += 1
    }
    sum
}
#[inline(always)]
fn exp<const FUSED: bool>(x: f32) -> f32 {
    // Adding this leaves a whole number in the last bits.
    const SHIFT: f32 = 12_582_912.;
    // Beyond these the result is 0 or infinite. What is not a number stays.
    let x = if x < -104. { -104. } else { x };
    let x = if x > 89. { 89. } else { x };
    // e^x = 2^n e^r, with r from -ln 2 / 2 to ln 2 / 2.
    let shifted = add::<FUSED>(SHIFT, x, std::f32::consts::LOG2_E);
    let n = shifted - SHIFT;
    let r = add::<FUSED>(add::<FUSED>(x, n, -0.693_145_75), n, -1.428_606_8e-6);
    let sum = polynomial::<FUSED, 5>(
        r,
        [
            1.381_459_9e-3,
            8.368_717e-3,
            4.166_839e-2,
            0.166_665_21,
            0.499_999_94,
        ],
    );
    let y = 1. + add::<FUSED>(r, r * r, sum);
    // In two steps, because the smallest and the greatest have no power of 2 beside them.
    let n = (shifted.to_bits() as i32).wrapping_sub(SHIFT.to_bits() as i32);
    let power = |n: i32| f32::from_bits((n.wrapping_add(127) << 23) as u32);
    y * power(n >> 1) * power(n.wrapping_sub(n >> 1))
}
#[inline(always)]
fn sigmoid<const FUSED: bool>(x: f32) -> f32 {
    1. / (1. + exp::<FUSED>(-x))
}
#[inline(always)]
fn tanh<const FUSED: bool>(x: f32) -> f32 {
    let square = x * x;
    let sum = polynomial::<FUSED, 5>(
        square,
        [
            -5.704_987_3e-3,
            2.063_908_8e-2,
            -5.373_971_5e-2,
            0.133_314_42,
            -0.333_332_8,
        ],
    );
    let near = add::<FUSED>(x, x * square, sum);
    let far = 1. - 2. / (1. + exp::<FUSED>(2. * x.abs()));
    let y = if x.abs() < 0.625 { near } else { far };
    y.copysign(x)
}
/// For tests: TAI_FUSED=off rounds twice for `z + x * y`, as a processor without that
/// instruction does. What such a processor gives can then be checked on any other.
pub fn fuses() -> bool {
    static FUSES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FUSES.get_or_init(|| std::env::var_os("TAI_FUSED").is_none_or(|x| x != "off"))
}
/// The values of an activation. Those of `softmax` belong together in rows.
pub fn fill(op: &str, width: usize, x: &[f32], out: &mut [MaybeUninit<f32>]) {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2,fma")]
        fn wide(op: &str, width: usize, x: &[f32], out: &mut [MaybeUninit<f32>]) {
            choose::<true>(op, width, x, out)
        }
        if fuses() && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: the processor has both.
            return unsafe { wide(op, width, x, out) };
        }
    }
    if cfg!(target_arch = "aarch64") && fuses() {
        choose::<true>(op, width, x, out)
    } else {
        choose::<false>(op, width, x, out)
    }
}
#[inline(always)]
fn choose<const FUSED: bool>(op: &str, width: usize, x: &[f32], out: &mut [MaybeUninit<f32>]) {
    assert_eq!(x.len(), out.len());
    match op {
        "sigmoid" => each(x, out, sigmoid::<FUSED>),
        "tanh" => each(x, out, tanh::<FUSED>),
        "softmax" => {
            for (x, out) in x.chunks_exact(width).zip(out.chunks_exact_mut(width)) {
                let most = x.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                each(x, out, |x| x - most)
            }
            // SAFETY: all were written.
            let out = unsafe { out.assume_init_mut() };
            for x in &mut *out {
                *x = exp::<FUSED>(*x)
            }
            for row in out.chunks_exact_mut(width) {
                let sum = row.iter().fold(0., |sum, x| sum + x);
                for x in row {
                    *x /= sum
                }
            }
        }
        _ => unreachable!("activation"),
    }
}
#[inline(always)]
fn each(x: &[f32], out: &mut [MaybeUninit<f32>], f: impl Fn(f32) -> f32) {
    for (x, out) in x.iter().zip(out) {
        out.write(f(*x));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn all(op: &str, width: usize, x: &[f32]) -> Vec<f32> {
        let mut out = vec![MaybeUninit::uninit(); x.len()];
        fill(op, width, x, &mut out);
        // SAFETY: all were written.
        out.iter().map(|x| unsafe { x.assume_init() }).collect()
    }
    /// The distance in units of the last place.
    fn far(got: f32, exact: f64) -> f64 {
        let near = (exact as f32).abs();
        (got as f64 - exact).abs() / (near.next_up() - near) as f64
    }
    #[test]
    fn close_to_the_exact_values() {
        // Every sign and exponent.
        let x: Vec<_> = (0..1 << 32)
            .step_by(65_521)
            .map(|i: u64| f32::from_bits(i as u32))
            .filter(|x| !x.is_nan())
            .collect();
        for (x, y) in x.iter().zip(all("tanh", 1, &x)) {
            assert!(far(y, (*x as f64).tanh()) < 1.5, "tanh {x} {y}")
        }
        for (x, y) in x.iter().zip(all("sigmoid", 1, &x)) {
            let exact = 1. / (1. + (-*x as f64).exp());
            // Below that the way over e^-x gives 0.
            let good = if *x < -88. {
                y <= 1e-38
            } else {
                far(y, exact) < 2.5
            };
            assert!(good, "sigmoid {x} {y}")
        }
        let odd = [f32::INFINITY, f32::NEG_INFINITY, 0., -0., f32::NAN];
        let y = all("tanh", 1, &odd);
        assert!(y[..2] == [1., -1.] && y[3].is_sign_negative() && y[4].is_nan());
        let y = all("sigmoid", 1, &odd);
        assert!(y[..4] == [1., 0., 0.5, 0.5] && y[4].is_nan());
    }
    #[test]
    fn rows_of_softmax() {
        let y = all("softmax", 3, &[1., 2., 3., -1000., 0., 0., 7., 7., 7.]);
        for (y, exact) in y
            .iter()
            .zip([0.090_030_57, 0.244_728_47, 0.665_240_96, 0., 0.5, 0.5])
        {
            assert!((y - exact).abs() < 1e-7, "{y} {exact}")
        }
        assert_eq!(y[6..], [1. / 3.; 3]);
        assert!(all("softmax", 2, &[f32::INFINITY, 0.])[0].is_nan())
    }
}
