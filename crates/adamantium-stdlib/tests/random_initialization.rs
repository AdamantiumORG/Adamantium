use adamantium_stdlib::random;

#[test]
fn concurrent_unseeded_random_numbers_make_progress() {
    let threads = (0..16)
        .map(|_| std::thread::spawn(|| (0..100).map(|_| random::next_u64()).collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    let mut values = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap())
        .collect::<Vec<_>>();
    assert!(values.iter().all(|value| *value != 0));
    values.sort_unstable();
    values.dedup();
    assert_eq!(values.len(), 1600);
}
