fn xs(x: u64) -> u64 { let a = x ^ (x << 13); let b = a ^ (a >> 7); b ^ (b << 17) }
fn slot(t: &[u64; 8192], k: u64) -> usize {
    let mut h = (k.wrapping_mul(11400714819323198485) >> 51) as usize;
    while t[h] != 0 && t[h] != k { h = (h + 1) & 8191; }
    h
}
fn main() {
    let mut x: u64 = std::hint::black_box(2463534242);
    let mut found: i64 = 0;
    for _ in 0..500 {
        let mut t = [0u64; 8192];
        let seed = x;
        for _ in 0..6000 { x = xs(x); let k = x | 1; let h = slot(&t, k); t[h] = k; }
        let mut y = seed;
        for _ in 0..6000 { y = xs(y); let k = y | 1; if t[slot(&t, k)] == k { found += 1; } }
        for _ in 0..6000 { y = xs(y); let k = (y | 1) ^ 1234567; if t[slot(&t, k)] == k { found += 1; } }
    }
    println!("{found}");
}
