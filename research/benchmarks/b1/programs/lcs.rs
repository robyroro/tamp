fn xs(x: u64) -> u64 { let a = x ^ (x << 13); let b = a ^ (a >> 7); b ^ (b << 17) }
fn main() {
    let mut s1 = [0u8; 3000];
    let mut s2 = [0u8; 3000];
    let mut x: u64 = std::hint::black_box(1234567);
    let mut total: i64 = 0;
    for _ in 0..6 {
        for i in 0..3000 { x = xs(x); s1[i] = (x >> 62) as u8; x = xs(x); s2[i] = (x >> 62) as u8; }
        let mut prev = [0i32; 3001];
        let mut cur = [0i32; 3001];
        for i in 1..3001 {
            for j in 1..3001 {
                if s1[i - 1] == s2[j - 1] { cur[j] = prev[j - 1] + 1; }
                else if prev[j] >= cur[j - 1] { cur[j] = prev[j]; }
                else { cur[j] = cur[j - 1]; }
            }
            prev = cur;
        }
        total += prev[3000] as i64;
    }
    println!("{total}");
}
