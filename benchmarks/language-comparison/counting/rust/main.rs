fn main() {
    let mut count: i32 = 0;
    for _ in 0..1_000_000 {
        count += 1;
    }
    println!("{count}");
}
