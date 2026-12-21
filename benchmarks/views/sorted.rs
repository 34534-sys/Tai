fn main() {
    let df: Vec<i64> = (0..2_000_000).collect();
    let a = &df[df.partition_point(|&n| n < 100_000)..];
    let b = &a[..a.partition_point(|&n| n < 1_900_000)];
    let c = &b[..1_500_000];
    println!(
        "{} {} {} {}",
        a.len(),
        b.len(),
        c.len(),
        c.iter().sum::<i64>()
    );
}
