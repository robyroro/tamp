fn a(i: i64, j: i64) -> f64 {
    1.0 / (((i + j) * (i + j + 1)) / 2 + (i + 1)) as f64
}
fn main() {
    let n = std::hint::black_box(1000i64);
    let mut u = [1.0f64; 1000];
    let mut v = [0.0f64; 1000];
    let mut t = [0.0f64; 1000];
    for _ in 0..10 {
        for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(i, j) * u[j as usize]; } t[i as usize] = s; }
        for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(j, i) * t[j as usize]; } v[i as usize] = s; }
        for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(i, j) * v[j as usize]; } t[i as usize] = s; }
        for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(j, i) * t[j as usize]; } u[i as usize] = s; }
    }
    let (mut vbv, mut vv) = (0.0f64, 0.0f64);
    for i in 0..1000 { vbv += u[i] * v[i]; vv += v[i] * v[i]; }
    println!("{:?}", vbv / vv);
}
