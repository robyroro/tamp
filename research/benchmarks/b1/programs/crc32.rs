fn main() {
    let mut table = [0u32; 256];
    for n in 0..256u32 {
        let mut c = n;
        for _ in 0..8 { if c & 1 == 1 { c = 3988292384 ^ (c >> 1); } else { c >>= 1; } }
        table[n as usize] = c;
    }
    let mut buf = [0u8; 65536];
    let mut x: u64 = std::hint::black_box(99991);
    for i in 0..65536 { x ^= x << 13; x ^= x >> 7; x ^= x << 17; buf[i] = (x >> 56) as u8; }
    let mut crc: u32 = 4294967295;
    for _ in 0..1500 {
        for i in 0..65536 { crc = table[((crc ^ buf[i] as u32) & 255) as usize] ^ (crc >> 8); }
    }
    println!("{}", crc ^ 4294967295);
}
