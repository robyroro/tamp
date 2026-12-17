fn tak(x: i64, y: i64, z: i64) -> i64 {
    if y < x { tak(tak(x - 1, y, z), tak(y - 1, z, x), tak(z - 1, x, y)) } else { z }
}
fn main() {
    let (a, b, c) = std::hint::black_box((24i64, 16i64, 8i64));
    let mut s: i64 = 0;
    // black_box on every first argument: without it, rustc without
    // overflow checks proves `tak` pure and calls it twice, not 20 times.
    for i in 0..20 { s += tak(std::hint::black_box(a + (i % 2)), b, c); }
    println!("{s}");
}
