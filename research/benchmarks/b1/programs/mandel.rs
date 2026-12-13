fn main() {
    let (rows, cols) = std::hint::black_box((800i64, 1200i64));
    let mut count: i64 = 0;
    for py in 0..rows {
        let y0 = py as f64 * 0.0025 - 1.0;
        for px in 0..cols {
            let x0 = px as f64 * 0.0025 - 2.0;
            let (mut x, mut y) = (0.0f64, 0.0f64);
            let mut it: i64 = 0;
            while it < 200 && x * x + y * y <= 4.0 {
                let xt = x * x - y * y + x0;
                y = 2.0 * x * y + y0;
                x = xt;
                it += 1;
            }
            count += it;
        }
    }
    println!("{count}");
}
