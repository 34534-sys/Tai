fn main() {
    let df: Vec<i64> = (0..2_000_000).collect();
    let a: Vec<_> = df.iter().copied().filter(|&n| n >= 100_000).collect();
    let b: Vec<_> = a.iter().copied().filter(|&n| n < 1_900_000).collect();
    let c = &b[..1_500_000];
    println!(
        "{} {} {} {}",
        a.len(),
        b.len(),
        c.len(),
        c.iter().sum::<i64>()
    );
}
