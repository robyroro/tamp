fn main() {
    let mut a = [0i32; 4096];
    let mut b = [0i32; 4096];
    for i in 0..4096usize { a[i] = (i % 100) as i32; b[i] = ((i * 7) % 100) as i32; }
    let mut s: i64 = 0;
    for _ in 0..30000 {
        // Re-read the arrays each round so the inner loop is not hoisted.
        let (a, b) = (std::hint::black_box(&a), std::hint::black_box(&b));
        let mut d: i32 = 0;
        for i in 0..4096 { d += a[i] * b[i]; }
        s += std::hint::black_box(d) as i64;
    }
    println!("{s}");
}
