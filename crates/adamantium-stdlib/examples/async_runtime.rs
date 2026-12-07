//! Reproducible host-runtime throughput smoke benchmark, not a language benchmark.
use adamantium_stdlib::asynchronous::{Actor, Runtime, channel, yield_now};
use std::hint::black_box;
use std::time::Instant;

fn report(name: &str, count: usize, start: Instant) {
    let elapsed = start.elapsed();
    println!(
        "{name}: {count} operations in {elapsed:?}; {:.0} operations/s",
        count as f64 / elapsed.as_secs_f64()
    );
}
fn main() {
    let runtime = Runtime::new(4).unwrap();
    let count = 20_000;
    let start = Instant::now();
    let tasks = runtime.spawn_many((0..count).map(|i| async move {
        yield_now().await;
        black_box(i)
    }));
    for (i, task) in tasks.into_iter().enumerate() {
        assert_eq!(task.join().unwrap(), i);
    }
    report("task spawn/yield/join", count, start);

    let (sender, receiver) = channel(Some(64)).unwrap();
    let start = Instant::now();
    let consumer = runtime.spawn(async move {
        let mut sum = 0;
        while let Some(value) = receiver.receive().await.unwrap() {
            sum += value;
        }
        sum
    });
    runtime
        .spawn(async move {
            for i in 0..count {
                sender.send(i).await.unwrap();
            }
        })
        .join()
        .unwrap();
    assert_eq!(consumer.join().unwrap(), count * (count - 1) / 2);
    report("bounded channel", count, start);

    let (result, observed) = std::sync::mpsc::channel();
    let actor = Actor::spawn(&runtime, Some(64), 0, move |sum, value| {
        *sum += value;
        if *sum == count {
            result.send(*sum).unwrap();
        }
    })
    .unwrap();
    let sender = actor.sender();
    let start = Instant::now();
    runtime
        .spawn(async move {
            for _ in 0..count {
                sender.send(1).await.unwrap();
            }
        })
        .join()
        .unwrap();
    assert_eq!(observed.recv().unwrap(), count);
    runtime.spawn(actor.shutdown()).join().unwrap().unwrap();
    report("actor mailbox", count, start);
    println!(
        "polling workers: {}; timer threads: 1",
        runtime.worker_count()
    );
}
