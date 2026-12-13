fn xs(x: u64) -> u64 { let a = x ^ (x << 13); let b = a ^ (a >> 7); b ^ (b << 17) }
fn main() {
    let mut a = [0i64; 8192];
    let mut x: u64 = std::hint::black_box(88172645463325252);
    let mut check: i64 = 0;
    for round in 0..180usize {
        for i in 0..8192 { x = xs(x); a[i] = (x >> 33) as i64; }
        let mut start: usize = 4096;
        while start > 0 {
            start -= 1;
            let mut root = start;
            while 2 * root + 1 < 8192 {
                let mut child = 2 * root + 1;
                if child + 1 < 8192 && a[child] < a[child + 1] { child += 1; }
                if a[root] < a[child] { a.swap(root, child); root = child; } else { break; }
            }
        }
        let mut end: usize = 8191;
        while end > 0 {
            a.swap(end, 0);
            let mut root = 0;
            while 2 * root + 1 < end {
                let mut child = 2 * root + 1;
                if child + 1 < end && a[child] < a[child + 1] { child += 1; }
                if a[root] < a[child] { a.swap(root, child); root = child; } else { break; }
            }
            end -= 1;
        }
        for i in 1..8192 { if a[i - 1] > a[i] { println!("-1"); } }
        check += a[(round * 97) % 8192];
    }
    println!("{check}");
}
