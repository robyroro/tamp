fn xs(x: u64) -> u64 { let a = x ^ (x << 13); let b = a ^ (a >> 7); b ^ (b << 17) }
fn main() {
    let mut a = [0i64; 8192];
    for i in 0..8192 { a[i] = i as i64 * 3 + 1; }
    let mut x: u64 = std::hint::black_box(777);
    let mut hits: i64 = 0;
    for _ in 0..2500000 {
        x = xs(x);
        let key = (x % 24600) as i64;
        let (mut lo, mut hi) = (0i64, 8192i64);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if a[mid as usize] < key { lo = mid + 1; } else { hi = mid; }
        }
        if lo < 8192 && a[lo as usize] == key { hits += 1; }
    }
    println!("{hits}");
}
