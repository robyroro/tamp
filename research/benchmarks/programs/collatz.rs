fn steps(n: i64) -> i64 {
    let mut x = n;
    let mut s = 0;
    while x != 1 {
        if x % 2 == 0 { x /= 2; } else { x = 3 * x + 1; }
        s += 1;
    }
    s
}
fn main() {
    let (mut best, mut arg) = (0, 0);
    for n in 1..2000000 {
        let s = steps(n);
        if s > best { best = s; arg = n; }
    }
    println!("{arg}");
    println!("{best}");
}
