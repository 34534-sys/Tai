use std::{hint::black_box as opaque, time::Instant};
struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f32>,
}
include!("tile.rs");
fn fib(n: i64) -> i64 {
    if n <= 1 { n } else { fib(n - 1) + fib(n - 2) }
}
fn matrix(simd: bool) -> i64 {
    let n = opaque(512usize);
    let fill = |x| Matrix {
        rows: n,
        cols: n,
        data: vec![x; n * n],
    };
    let a = fill(opaque(1.5));
    let b = fill(opaque(2.));
    let mut c = fill(0.);
    if simd {
        // ARM64 Mac, 512 divides into whole 4x16 tiles.
        assert!(n.is_multiple_of(16) && std::arch::is_aarch64_feature_detected!("neon"));
        unsafe { tiled(&a, &b, &mut c) }
    } else {
        for (row, out) in a.data.chunks_exact(n).zip(c.data.chunks_exact_mut(n)) {
            for (&x, br) in row.iter().zip(b.data.chunks_exact(n)) {
                for (z, y) in out.iter_mut().zip(br) {
                    *z += x * y
                }
            }
        }
    }
    c.data.iter().map(|&x| x as f64).sum::<f64>() as i64
}
fn run(case: &str) -> i64 {
    match case {
        "sum" => {
            let mut s = 0i64;
            for i in 0..opaque(1000000i64) {
                s += i
            }
            s
        }
        "index" => {
            let a = opaque([2i64, 4, 6, 8]);
            let mut s = 0;
            for i in 0..opaque(500000usize) {
                s += a[i % 4]
            }
            s
        }
        "fib" => fib(opaque(27)),
        "matrix" => matrix(true),
        "plain" => matrix(false),
        _ => panic!(),
    }
}
fn main() {
    let case = std::env::args().nth(1).unwrap();
    let bench = std::env::args().nth(2).is_some();
    let mut times = vec![];
    for i in 0..if bench { 10 } else { 1 } {
        let start = Instant::now();
        println!("{}", opaque(run(&case)));
        if i > 0 {
            times.push(start.elapsed().as_secs_f64() * 1000.)
        }
    }
    if bench {
        times.sort_by(f64::total_cmp);
        eprintln!("median {:.6}", times[4])
    }
}
