fn main() {
    let n = std::hint::black_box(2_000_000i64);
    let a: Vec<i64> = (0..n).map(|i| i % 100).collect();
    let b: Vec<f64> = a
        .iter()
        .zip(&a)
        .map(|(&x, &y)| x as f64 + y as f64)
        .collect();
    println!(
        "{} {} {} {}",
        a.len(),
        a.iter().map(|&i| i as f64).sum::<f64>(),
        b.iter().sum::<f64>(),
        b.iter().zip(&b).map(|(x, y)| x * y).sum::<f64>()
    );
}
