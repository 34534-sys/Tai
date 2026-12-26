// Functions of so few steps that native programs have them without the rest of `math.rs`,
// which takes longer to build.

/// SplitMix64, for simulations that can be repeated.
#[inline]
pub fn random(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.
}
/// Milliseconds since the first call.
#[cfg(target_arch = "wasm32")]
pub fn clock(_: &mut Option<std::time::Instant>) -> f64 {
    crate::playground::clock()
}
/// Milliseconds since the first call.
#[cfg(not(target_arch = "wasm32"))]
pub fn clock(start: &mut Option<std::time::Instant>) -> f64 {
    let start = start.get_or_insert_with(std::time::Instant::now);
    start.elapsed().as_secs_f64() * 1000.
}
