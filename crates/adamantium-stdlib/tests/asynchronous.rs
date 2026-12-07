use adamantium_stdlib::asynchronous::{
    Actor, Runtime, Task, TaskState, channel, current_task, current_worker, yield_now,
};
use std::collections::HashSet;
use std::future::{Future, pending, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::Poll;
use std::thread;
use std::time::{Duration, Instant};

fn wait<T: Send + 'static>(task: Task<T>) -> adamantium_stdlib::Result<T> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !task.is_finished() {
        assert!(
            Instant::now() < deadline,
            "task {} timed out in {:?}",
            task.id(),
            task.state()
        );
        thread::sleep(Duration::from_millis(1));
    }
    task.join()
}

#[test]
fn dormant_creation_returns_values_and_legacy_spawn_still_works() {
    let runtime = Runtime::new(2).unwrap();
    let ran = Arc::new(AtomicUsize::new(0));
    let seen = ran.clone();
    let task = runtime.create(async move {
        seen.fetch_add(1, Ordering::SeqCst);
        42
    });
    assert_eq!(task.state(), TaskState::Created);
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    task.schedule();
    assert_eq!(wait(task).unwrap(), 42);
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert_eq!(Task::spawn(|| 21 * 2).join().unwrap(), 42);
    assert!(Runtime::new(0).is_err());
}

#[test]
fn nested_await_and_yield_progress_on_one_worker() {
    let runtime = Runtime::new(1).unwrap();
    let child = runtime.create(async {
        yield_now().await;
        21
    });
    let parent = runtime.spawn(async move { child.await.unwrap() * 2 });
    assert_eq!(wait(parent).unwrap(), 42);
    let child = runtime.create(async { 1 });
    let bad = runtime.spawn(async move { child.join() });
    assert!(wait(bad).unwrap().unwrap_err().message.contains("await"));
}

#[test]
fn multiple_tasks_execute_in_parallel_on_exactly_two_pool_workers() {
    let runtime = Runtime::new(2).unwrap();
    let (started, observed) = mpsc::channel();
    let mut releases = Vec::new();
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let started = started.clone();
        let (release, gate) = mpsc::channel();
        releases.push(release);
        tasks.push(runtime.spawn(async move {
            started
                .send((thread::current().id(), current_worker(), current_task()))
                .unwrap();
            // Deliberately hold each poll to establish actual overlapping execution.
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
        }));
    }
    let first = observed.recv_timeout(Duration::from_secs(3)).unwrap();
    let second = observed.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    assert_ne!(first.2, second.2);
    for release in releases {
        release.send(()).unwrap();
    }
    for task in tasks {
        wait(task).unwrap();
    }
    assert_eq!(runtime.worker_count(), 2);
    assert_eq!(current_worker(), None);
    assert_eq!(current_task(), None);
}

#[test]
fn timer_suspension_does_not_block_the_only_worker() {
    let runtime = Runtime::new(1).unwrap();
    let sleep = runtime.sleep(Duration::from_millis(100));
    let sleeper = runtime.spawn(async move {
        sleep.await.unwrap();
        7
    });
    assert_eq!(wait(runtime.spawn(async { 42 })).unwrap(), 42);
    assert!(!sleeper.is_finished());
    assert_eq!(wait(sleeper).unwrap(), 7);
}

#[test]
fn cancellation_completes_created_and_suspended_tasks_and_releases_captures() {
    struct Dropped(Arc<AtomicUsize>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let runtime = Runtime::new(1).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let guard = Dropped(drops.clone());
    let task = runtime.create(async move {
        let _guard = guard;
        pending::<()>().await
    });
    task.cancel();
    assert!(wait(task).unwrap_err().message.contains("cancelled"));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let sleep = runtime.sleep(Duration::from_secs(3600));
    let task = runtime.spawn(sleep);
    task.cancel();
    assert!(wait(task).is_err());
}

#[test]
fn shutdown_completes_dormant_pending_and_detached_tasks() {
    let runtime = Runtime::new(2).unwrap();
    let dormant = runtime.create(async { 1 });
    let sleeping = runtime.spawn(pending::<()>());
    drop(runtime.spawn(pending::<()>()));
    runtime.shutdown();
    assert_eq!(dormant.state(), TaskState::Cancelled);
    assert_eq!(sleeping.state(), TaskState::Cancelled);
    assert!(dormant.join().is_err());
    assert!(sleeping.join().is_err());
    assert_eq!(runtime.active_tasks(), 0);
    assert!(runtime.spawn(async { 1 }).join().is_err());
    runtime.shutdown();
}

#[test]
#[cfg(panic = "unwind")]
fn task_panics_and_destructor_panics_do_not_kill_workers() {
    let runtime = Runtime::new(1).unwrap();
    let task = runtime.spawn(async { panic!("worker failed") });
    assert_eq!(wait(task).unwrap_err().message, "task panicked");
    struct BadDrop;
    impl Drop for BadDrop {
        fn drop(&mut self) {
            panic!("bad destructor");
        }
    }
    let guard = BadDrop;
    let task = runtime.create(async move {
        let _guard = guard;
        pending::<()>().await
    });
    task.cancel();
    assert!(wait(task).is_err());
    assert_eq!(wait(runtime.spawn(async { 42 })).unwrap(), 42);
    assert_eq!(
        Task::spawn(|| panic!("legacy panic"))
            .join()
            .unwrap_err()
            .message,
        "task panicked"
    );
}

#[test]
fn bounded_channel_backpressure_close_and_cancellation() {
    let runtime = Runtime::new(1).unwrap();
    let (sender, receiver) = channel(Some(1)).unwrap();
    let sent = sender.clone();
    wait(runtime.spawn(async move { sent.send(1).await }))
        .unwrap()
        .unwrap();
    let sent = sender.clone();
    let blocked = runtime.spawn(async move { sent.send(2).await });
    let deadline = Instant::now() + Duration::from_secs(3);
    while blocked.state() != TaskState::Suspended {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    let received = receiver.clone();
    assert_eq!(
        wait(runtime.spawn(async move { received.receive().await }))
            .unwrap()
            .unwrap(),
        Some(1)
    );
    wait(blocked).unwrap().unwrap();
    sender.close();
    let task = runtime.spawn(async move {
        assert_eq!(receiver.receive().await.unwrap(), Some(2));
        assert_eq!(receiver.receive().await.unwrap(), None);
    });
    wait(task).unwrap();
    assert!(
        wait(runtime.spawn(async move { sender.send(3).await }))
            .unwrap()
            .is_err()
    );
    assert!(channel::<u8>(Some(0)).is_err());
}

#[test]
fn channel_waiters_are_removed_on_cancellation_and_endpoint_drop_wakes_peers() {
    let runtime = Runtime::new(1).unwrap();
    let (sender, receiver) = channel::<u8>(None).unwrap();
    let cloned = receiver.clone();
    let task = runtime.spawn(async move { cloned.receive().await });
    task.cancel();
    assert!(wait(task).is_err());
    drop(sender);
    assert_eq!(
        wait(runtime.spawn(async move { receiver.receive().await }))
            .unwrap()
            .unwrap(),
        None
    );
    let (sender, receiver) = channel(Some(1)).unwrap();
    drop(receiver);
    assert!(
        wait(runtime.spawn(async move { sender.send(1).await }))
            .unwrap()
            .is_err()
    );
}

#[test]
fn channel_operations_own_their_endpoints() {
    let runtime = Runtime::new(1).unwrap();
    let (sender, receiver) = channel(Some(1)).unwrap();
    let sending = sender.send(42);
    drop(sender);
    wait(runtime.spawn(sending)).unwrap().unwrap();
    let receiving = receiver.receive();
    drop(receiver);
    assert_eq!(wait(runtime.spawn(receiving)).unwrap().unwrap(), Some(42));
}

#[test]
fn mpmc_owned_messages_are_delivered_exactly_once() {
    let runtime = Runtime::new(4).unwrap();
    let (sender, receiver) = channel(Some(7)).unwrap();
    let mut producers = Vec::new();
    for producer in 0..8 {
        let sender = sender.clone();
        producers.push(runtime.spawn(async move {
            for i in 0..500 {
                sender.send(producer * 500 + i).await.unwrap();
            }
        }));
    }
    drop(sender);
    let mut consumers = Vec::new();
    let values = Arc::new(Mutex::new(Vec::new()));
    for _ in 0..4 {
        let receiver = receiver.clone();
        let values = values.clone();
        consumers.push(runtime.spawn(async move {
            while let Some(value) = receiver.receive().await.unwrap() {
                values.lock().unwrap().push(value);
            }
        }));
    }
    drop(receiver);
    for task in producers {
        wait(task).unwrap();
    }
    for task in consumers {
        wait(task).unwrap();
    }
    let mut values = values.lock().unwrap();
    values.sort_unstable();
    assert_eq!(*values, (0..4000).collect::<Vec<_>>());
}

#[test]
fn actors_keep_private_state_and_order_and_can_message_other_actors() {
    let runtime = Runtime::new(2).unwrap();
    let (reply, replies) = mpsc::channel();
    let sink = Actor::spawn(&runtime, None, Vec::new(), move |state, value| {
        state.push(value);
        reply.send(state.clone()).unwrap();
    })
    .unwrap();
    let downstream = sink.sender();
    let source = Actor::spawn(&runtime, None, 0, move |state, value| {
        *state += value;
        downstream.try_send(*state).unwrap();
    })
    .unwrap();
    let sender = source.sender();
    wait(runtime.spawn(async move {
        for _ in 0..100 {
            sender.send(1).await.unwrap();
        }
    }))
    .unwrap();
    for i in 1..=100 {
        assert_eq!(
            replies.recv_timeout(Duration::from_secs(3)).unwrap(),
            (1..=i).collect::<Vec<_>>()
        );
    }
    wait(runtime.spawn(source.shutdown())).unwrap().unwrap();
    wait(runtime.spawn(sink.shutdown())).unwrap().unwrap();
}

#[test]
fn thousands_of_tasks_use_only_configured_workers_and_handle_wake_storms() {
    let runtime = Runtime::new(3).unwrap();
    let workers = Arc::new(Mutex::new(HashSet::new()));
    let tasks = (0..5000)
        .map(|i| {
            let workers = workers.clone();
            runtime.spawn(async move {
                for _ in 0..3 {
                    workers.lock().unwrap().insert(thread::current().id());
                    yield_now().await;
                }
                i
            })
        })
        .collect::<Vec<_>>();
    for (i, task) in tasks.into_iter().enumerate() {
        assert_eq!(wait(task).unwrap(), i);
    }
    assert!(workers.lock().unwrap().len() <= 3);
    let mut polls = 0;
    let storm = runtime.spawn(poll_fn(move |cx| {
        polls += 1;
        if polls == 100 {
            return Poll::Ready(polls);
        }
        let waker = cx.waker().clone();
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        waker.wake_by_ref();
                    }
                });
            }
        });
        Poll::Pending
    }));
    assert_eq!(wait(storm).unwrap(), 100);
    assert_eq!(runtime.active_tasks(), 0);
}

#[test]
fn many_actors_share_workers_and_shutdown_without_dedicated_threads() {
    let runtime = Runtime::new(2).unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let actors = (0..1000)
        .map(|_| {
            let seen = seen.clone();
            Actor::spawn(&runtime, Some(1), 0, move |state, value| {
                *state += value;
                assert_eq!(*state, 1);
                seen.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap()
        })
        .collect::<Vec<_>>();
    let mut completions = Vec::new();
    for actor in actors {
        let sender = actor.sender();
        completions.push(runtime.spawn(async move {
            sender.send(1).await.unwrap();
            actor.shutdown().await.unwrap();
        }));
    }
    for task in completions {
        wait(task).unwrap();
    }
    assert_eq!(seen.load(Ordering::SeqCst), 1000);
    assert_eq!(runtime.worker_count(), 2);
    assert_eq!(runtime.active_tasks(), 0);
}

#[test]
fn poll_serialization_survives_wake_before_pending() {
    struct Wakes {
        polls: usize,
        running: Arc<AtomicUsize>,
    }
    impl Future for Wakes {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<()> {
            assert_eq!(self.running.fetch_add(1, Ordering::SeqCst), 0);
            self.polls += 1;
            if self.polls < 1000 {
                cx.waker().wake_by_ref();
            }
            thread::yield_now();
            self.running.fetch_sub(1, Ordering::SeqCst);
            if self.polls == 1000 {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }
    }
    let runtime = Runtime::new(4).unwrap();
    wait(runtime.spawn(Wakes {
        polls: 0,
        running: Arc::new(AtomicUsize::new(0)),
    }))
    .unwrap();
}

#[test]
fn last_runtime_owner_can_be_dropped_inside_a_worker() {
    let runtime = Arc::new(Runtime::new(2).unwrap());
    let owner = runtime.clone();
    let pending = runtime.spawn(pending::<()>());
    let (release, gate) = channel::<()>(Some(1)).unwrap();
    let task = runtime.spawn(async move {
        gate.receive().await.unwrap();
        drop(owner);
        42
    });
    drop(runtime);
    release.try_send(()).unwrap();
    // Shutdown raced with this poll completing, so either terminal outcome is valid.
    let _ = wait(task);
    assert!(wait(pending).is_err());
}

#[test]
#[cfg(panic = "unwind")]
fn failed_actor_is_isolated_and_closes_its_mailbox() {
    let runtime = Runtime::new(1).unwrap();
    let failed = Actor::spawn(&runtime, None, (), |_, _: u8| panic!("listener failed")).unwrap();
    let sender = failed.sender();
    sender.try_send(1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while failed.state() != TaskState::Failed {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(sender.try_send(2).is_err());
    assert!(wait(runtime.spawn(failed.shutdown())).unwrap().is_err());
    assert_eq!(wait(runtime.spawn(async { 42 })).unwrap(), 42);
}

#[test]
fn cancelling_a_pending_send_leaves_no_message_or_stale_waiter() {
    let runtime = Runtime::new(1).unwrap();
    let (sender, receiver) = channel(Some(1)).unwrap();
    sender.try_send(1).unwrap();
    let sent = sender.clone();
    let task = runtime.spawn(async move { sent.send(2).await });
    let deadline = Instant::now() + Duration::from_secs(3);
    while task.state() != TaskState::Suspended {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    task.cancel();
    assert!(wait(task).is_err());
    sender.close();
    wait(runtime.spawn(async move {
        assert_eq!(receiver.receive().await.unwrap(), Some(1));
        assert_eq!(receiver.receive().await.unwrap(), None);
    }))
    .unwrap();
}

#[test]
fn batch_spawn_and_join_preserve_order_and_application_errors() {
    let runtime = Runtime::new(2).unwrap();
    let tasks = runtime.spawn_many((0..100).map(|i| async move {
        yield_now().await;
        if i == 42 {
            Err("application error")
        } else {
            Ok(i)
        }
    }));
    let results = wait(runtime.spawn(adamantium_stdlib::asynchronous::join_all(tasks))).unwrap();
    assert_eq!(results.len(), 100);
    for (i, result) in results.into_iter().enumerate() {
        assert_eq!(
            result.unwrap(),
            if i == 42 {
                Err("application error")
            } else {
                Ok(i)
            }
        );
    }
    let task = runtime.create(async { 1 });
    task.cancel();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !task.is_finished() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(task.failure().unwrap().message.contains("cancelled"));
    assert!(task.join().is_err());
}

#[test]
fn running_cancellation_is_cooperative_and_immutable_data_can_be_shared() {
    const TEXT: &str = "immutable shared payload";
    let runtime = Runtime::new(2).unwrap();
    let text: Arc<str> = Arc::from(TEXT);
    let captured = text.clone();
    let (started, observed) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let task = runtime.spawn(async move {
        started.send(()).unwrap();
        gate.recv_timeout(Duration::from_secs(3)).unwrap();
        captured.len()
    });
    observed.recv_timeout(Duration::from_secs(3)).unwrap();
    task.cancel();
    assert_eq!(task.state(), TaskState::Running);
    assert_eq!(text.as_ref(), TEXT);
    release.send(()).unwrap();
    assert!(wait(task).is_err());
    assert_eq!(
        wait(runtime.spawn(async move { text.len() })).unwrap(),
        TEXT.len()
    );
}

#[test]
fn concurrent_actor_producers_cannot_corrupt_private_state() {
    use adamantium_stdlib::asynchronous::Sender;
    enum Message {
        Add,
        Read(Sender<usize>),
    }
    let runtime = Runtime::new(4).unwrap();
    let actor = Actor::spawn(&runtime, Some(11), 0, |state, message| match message {
        Message::Add => *state += 1,
        Message::Read(reply) => reply.try_send(*state).unwrap(),
    })
    .unwrap();
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let address = actor.sender();
        tasks.push(runtime.spawn(async move {
            for _ in 0..500 {
                address.send(Message::Add).await.unwrap();
            }
        }));
    }
    for task in tasks {
        wait(task).unwrap();
    }
    let (reply, result) = channel(None).unwrap();
    let address = actor.sender();
    let value = runtime.spawn(async move {
        address.send(Message::Read(reply)).await.unwrap();
        result.receive().await.unwrap()
    });
    assert_eq!(wait(value).unwrap(), Some(4000));
    wait(runtime.spawn(actor.shutdown())).unwrap().unwrap();
}
