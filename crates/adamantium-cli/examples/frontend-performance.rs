//! Benchmark the production frontend using a source file supplied on the command line.
use std::{hint::black_box, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let source = std::fs::read_to_string(args.next().expect("source path")).unwrap();
    let iterations: usize = args.next().map_or(100, |text| text.parse().unwrap());
    assert!(iterations > 0);
    for _ in 0..5 {
        adamantium_cli::check_frontend_input(black_box(&source), false).unwrap();
    }
    let mut samples = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..iterations {
            adamantium_cli::check_frontend_input(black_box(&source), false).unwrap();
        }
        samples.push(start.elapsed().as_secs_f64() * 1e6 / iterations as f64);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "median_us,min_us,max_us\n{:.3},{:.3},{:.3}",
        samples[3], samples[0], samples[6]
    );
}
