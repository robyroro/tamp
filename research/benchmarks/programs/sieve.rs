fn sieve() -> i64 {
    let mut c = [false; 65536];
    let mut n = 0;
    for i in 2..65536usize {
        if !c[i] {
            n += 1;
            let mut j = i * i;
            while j < 65536 { c[j] = true; j += i; }
        }
    }
    n
}
fn main() {
    let mut t: i64 = 0;
    // Indirect call through black_box so the pure call is not hoisted.
    for _ in 0..3000 { let f: fn() -> i64 = std::hint::black_box(sieve); t += f(); }
    println!("{t}");
}
