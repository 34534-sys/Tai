use std::time::Instant;
fn fib(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    fib(n - 1) + fib(n - 2)
}
fn main() {
    let n = std::env::args().nth(1).unwrap().parse().unwrap();
    let start = Instant::now();
    let answer = fib(n);
    println!("{} {}", start.elapsed().as_secs_f64() * 1000., answer);
}
