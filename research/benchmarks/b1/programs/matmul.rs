fn main() {
    let mut a = [0.0f64; 4096];
    let mut b = [0.0f64; 4096];
    let mut c = [0.0f64; 4096];
    for i in 0..64usize {
        for j in 0..64usize {
            a[i * 64 + j] = ((i * 7 + j * 3) % 17) as f64 * 0.25;
            b[i * 64 + j] = ((i * 5 + j * 11) % 13) as f64 * 0.5;
        }
    }
    let rounds = std::hint::black_box(500usize);
    let mut t = 0.0f64;
    for r in 0..rounds {
        b[(r * 61) % 4096] += 1.0;
        for i in 0..64usize {
            for j in 0..64usize {
                let mut s = 0.0f64;
                for k in 0..64usize {
                    s += a[i * 64 + k] * b[k * 64 + j];
                }
                c[i * 64 + j] = s;
            }
        }
        t += c[(r * 67) % 4096];
    }
    println!("{t:?}");
}
