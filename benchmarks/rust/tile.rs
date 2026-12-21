#[target_feature(enable="neon")]
unsafe fn tiled(a: &Matrix, b: &Matrix, c: &mut Matrix) {
    use std::arch::aarch64::*;
    for i in (0..a.rows).step_by(4) {
        for j in (0..b.cols).step_by(16) {
            let mut acc = [[vdupq_n_f32(0.); 4]; 4];
            for k in 0..a.cols {
                // SAFETY: k < b.rows and j..j+16 lies in the row. Each A row contains k.
                unsafe {
                    let p = b.data.as_ptr().add(k * b.cols + j);
                    let v = [
                        vld1q_f32(p),
                        vld1q_f32(p.add(4)),
                        vld1q_f32(p.add(8)),
                        vld1q_f32(p.add(12)),
                    ];
                    // Explicit unrolling also keeps the tile in registers under opt-level s.
                    macro_rules! row {
                        ($r:literal) => {{
                            let x = *a.data.get_unchecked((i + $r) * a.cols + k);
                            let z = &mut acc[$r];
                            z[0] = vfmaq_n_f32(z[0], v[0], x);
                            z[1] = vfmaq_n_f32(z[1], v[1], x);
                            z[2] = vfmaq_n_f32(z[2], v[2], x);
                            z[3] = vfmaq_n_f32(z[3], v[3], x);
                        }};
                    }
                    row!(0);
                    row!(1);
                    row!(2);
                    row!(3);
                }
            }
            for (r, row) in acc.iter().enumerate() {
                for (q, &z) in row.iter().enumerate() {
                    // SAFETY: i+r < c.rows and j+4*q..j+4*q+4 fits c.cols.
                    unsafe { vst1q_f32(c.data.as_mut_ptr().add((i + r) * c.cols + j + 4 * q), z) }
                }
            }
        }
    }
}
