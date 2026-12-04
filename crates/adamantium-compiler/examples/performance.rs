//! Dependency-free release benchmark. Run with `cargo run --release -p
//! adamantium-compiler --example performance -- [iterations]`.
use adamantium_types::{Type, Value, display};
use std::{hint::black_box, time::Instant};

fn measure(name: &str, iterations: usize, mut operation: impl FnMut()) {
    for _ in 0..5 {
        operation();
    }
    let mut samples = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..iterations {
            operation();
        }
        samples.push(start.elapsed().as_secs_f64() * 1e6 / iterations as f64);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name},{:.3},{:.3},{:.3}",
        samples[3], samples[0], samples[6]
    );
}

fn main() {
    let iterations = std::env::args()
        .nth(1)
        .map_or(100, |text| text.parse().unwrap());
    assert!(iterations > 0);
    let source = "var bad = 1.2.3; @ \"bad\\q\";\n".repeat(500);
    // Representative source text, including UTF-8 strings and comments.
    let language =
        "fun main() { var items = List[1, 2, 3]; print.newline(\"hello 世界\"); }\n".repeat(500);
    let strings = format!(
        "fun main() {{ print.newline(\"{}\"); }}",
        "hello 世界 ".repeat(4096)
    );
    println!("case,median_us,min_us,max_us");
    for (name, text) in [
        ("lex_mixed", language.as_str()),
        ("lex_long_string", strings.as_str()),
        ("lex_recovery", source.as_str()),
    ] {
        measure(name, iterations, || {
            black_box(adamantium_lexer::lex_recovering(black_box(text)));
        });
    }
    measure("frontend_diagnostics", iterations, || {
        black_box(adamantium_compiler::frontend_diagnostics(black_box(
            &language,
        )));
    });
    let values: Vec<_> = (0..4096).map(|lo| Value { lo, hi: 0 }).collect();
    let list = Value {
        lo: values.as_ptr() as u64,
        hi: values.len() as u64,
    };
    let list_type = Type::List(Type::I32.id());
    measure("display_list_4096", iterations, || {
        black_box(display(black_box(list), list_type).unwrap());
    });
}
