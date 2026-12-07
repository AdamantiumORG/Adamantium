use crate::{Error, Result};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::timer::{Sleep, Timer};

thread_local! {
    static WORKER: Cell<Option<usize>> = const { Cell::new(None) };
    static TASK: Cell<Option<u64>> = const { Cell::new(None) };
}
pub fn current_worker() -> Option<usize> {
    WORKER.get()
}
pub fn current_task() -> Option<u64> {
    TASK.get()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TaskState {
    Created,
    Scheduled,
    Running,
    Suspended,
    Completed,
    Failed,
    Cancelled,
}
impl TaskState {
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}
trait Runnable: Send + Sync {
    fn poll(self: Arc<Self>);
    fn request_cancel(&self) -> bool;
}
struct Queue {
    ready: VecDeque<Arc<dyn Runnable>>,
    active: HashMap<u64, Arc<dyn Runnable>>,
    stopping: bool,
}
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}
// Wake state: an in-progress poll records notifications instead of letting
// another worker block on the same future. Only Idle -> Queued inserts work.
const IDLE: u8 = 0;
const QUEUED: u8 = 1;
const POLLING: u8 = 2;
const NOTIFIED: u8 = 3;
const TERMINAL: u8 = 4;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Owns a fixed number of polling workers and one timer thread.
/// Dropping it requests cancellation and joins its threads. Polls must cooperate.
pub struct Runtime {
    shared: Arc<Shared>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    pub(super) timer: Arc<Timer>,
}
impl Runtime {
    pub fn new(workers: usize) -> Result<Self> {
        if workers == 0 {
            return Err(Error::new("async.runtime", "worker count must be positive"));
        }
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                ready: VecDeque::new(),
                active: HashMap::new(),
                stopping: false,
            }),
            ready: Condvar::new(),
        });
        let timer = Timer::new()?;
        let runtime = Self {
            shared,
            workers: Mutex::new(Vec::new()),
            timer,
        };
        for id in 0..workers {
            let shared = runtime.shared.clone();
            let worker = thread::Builder::new()
                .name(format!("adamantium-worker-{id}"))
                .spawn(move || {
                    WORKER.set(Some(id));
                    loop {
                        let task = {
                            let mut queue = shared.queue.lock().unwrap();
                            while queue.ready.is_empty() && !queue.stopping {
                                queue = shared.ready.wait(queue).unwrap();
                            }
                            if queue.ready.is_empty() && queue.stopping {
                                break;
                            }
                            queue.ready.pop_front().unwrap()
                        };
                        // Detached result destructors also execute on the worker.
                        let _ = catch_unwind(AssertUnwindSafe(|| task.poll()));
                        TASK.set(None);
                    }
                    WORKER.set(None);
                })
                .map_err(|error| Error::new("async.runtime", error))?;
            runtime.workers.lock().unwrap().push(worker);
        }
        Ok(runtime)
    }
    pub fn worker_count(&self) -> usize {
        self.workers.lock().unwrap().len()
    }
    pub fn active_tasks(&self) -> usize {
        self.shared.queue.lock().unwrap().active.len()
    }
    /// Constructs a dormant task. No future code runs until `schedule` is called.
    pub fn create<F>(&self, future: F) -> Task<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let core = Arc::new(Core {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            scheduler: Arc::downgrade(&self.shared),
            future: Mutex::new(Some(
                Box::pin(future) as Pin<Box<dyn Future<Output = F::Output> + Send>>
            )),
            completion: Mutex::new(Completion {
                result: None,
                waiter: None,
            }),
            completed: Condvar::new(),
            state: AtomicU8::new(TaskState::Created as u8),
            wake_state: AtomicU8::new(IDLE),
            cancelled: AtomicBool::new(false),
        });
        // Created tasks are tracked too, so shutdown completes dormant handles.
        let mut queue = self.shared.queue.lock().unwrap();
        if queue.stopping {
            drop(queue);
            core.cancel_now();
        } else {
            queue.active.insert(core.id, core.clone());
        }
        Task { core }
    }
    pub fn spawn<F>(&self, future: F) -> Task<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let task = self.create(future);
        task.schedule();
        task
    }
    pub fn spawn_many<F>(&self, futures: impl IntoIterator<Item = F>) -> Vec<Task<F::Output>>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        futures
            .into_iter()
            .map(|future| self.spawn(future))
            .collect()
    }
    pub fn sleep(&self, duration: Duration) -> Sleep {
        Sleep::new(&self.timer, duration)
    }
    /// Idempotent cancellation shutdown. Does not forcibly interrupt a poll.
    pub fn shutdown(&self) {
        {
            let mut queue = self.shared.queue.lock().unwrap();
            if !queue.stopping {
                queue.stopping = true;
                let tasks = queue
                    .active
                    .drain()
                    .map(|(_, task)| task)
                    .collect::<Vec<_>>();
                for task in tasks {
                    if task.request_cancel() {
                        queue.ready.push_back(task);
                    }
                }
            }
        }
        self.shared.ready.notify_all();
        self.timer.shutdown();
        let workers = std::mem::take(&mut *self.workers.lock().unwrap());
        for worker in workers {
            // Joining another worker here can deadlock if it is waiting to poll
            // the task currently dropping this runtime. Worker-side shutdown
            // detaches the threads; they drain cancellations after this poll.
            if current_worker().is_none() {
                let _ = worker.join();
            }
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Completion<T> {
    result: Option<Result<T>>,
    waiter: Option<Waker>,
}
struct Core<T> {
    id: u64,
    scheduler: Weak<Shared>,
    future: Mutex<Option<Pin<Box<dyn Future<Output = T> + Send>>>>,
    completion: Mutex<Completion<T>>,
    completed: Condvar,
    state: AtomicU8,
    wake_state: AtomicU8,
    cancelled: AtomicBool,
}
impl<T: Send + 'static> Core<T> {
    // Returns true only to the caller responsible for inserting the queue entry.
    fn notify(&self) -> bool {
        let mut observed = self.wake_state.load(Ordering::Acquire);
        loop {
            let next = match observed {
                IDLE => QUEUED,
                POLLING => NOTIFIED,
                _ => return false,
            };
            match self.wake_state.compare_exchange_weak(
                observed,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return next == QUEUED,
                Err(actual) => observed = actual,
            }
        }
    }
    fn enqueue(self: &Arc<Self>) {
        if let Some(shared) = self.scheduler.upgrade() {
            let mut queue = shared.queue.lock().unwrap();
            if !queue.stopping && self.notify() {
                if self.state() == TaskState::Created {
                    self.state
                        .store(TaskState::Scheduled as u8, Ordering::Release);
                }
                queue.ready.push_back(self.clone());
                shared.ready.notify_one();
            }
        }
    }
    fn suspend(self: &Arc<Self>) {
        if self
            .wake_state
            .compare_exchange(POLLING, IDLE, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            // A wake occurred during poll; consume it with exactly one new poll.
            if let Some(shared) = self.scheduler.upgrade() {
                let mut queue = shared.queue.lock().unwrap();
                self.wake_state.store(QUEUED, Ordering::Release);
                queue.ready.push_back(self.clone());
                shared.ready.notify_one();
            }
        }
    }
    fn cancel_now(&self) {
        let mut future = self.future.lock().unwrap();
        let _ = catch_unwind(AssertUnwindSafe(|| drop(future.take())));
        self.finish(
            Err(Error::new("async.join", "task cancelled")),
            TaskState::Cancelled,
        );
    }
    fn state(&self) -> TaskState {
        match self.state.load(Ordering::Acquire) {
            0 => TaskState::Created,
            1 => TaskState::Scheduled,
            2 => TaskState::Running,
            3 => TaskState::Suspended,
            4 => TaskState::Completed,
            5 => TaskState::Failed,
            _ => TaskState::Cancelled,
        }
    }
    // Called with the future lock held; exactly one terminal publication.
    fn finish(&self, result: Result<T>, state: TaskState) {
        self.wake_state.store(TERMINAL, Ordering::Release);
        if let Some(shared) = self.scheduler.upgrade() {
            shared.queue.lock().unwrap().active.remove(&self.id);
        }
        let waiter = {
            let mut completion = self.completion.lock().unwrap();
            completion.result = Some(result);
            self.state.store(state as u8, Ordering::Release);
            completion.waiter.take()
        };
        self.completed.notify_all();
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }
}
impl<T: Send + 'static> Runnable for Core<T> {
    fn request_cancel(&self) -> bool {
        self.cancelled.store(true, Ordering::Release);
        self.notify()
    }
    fn poll(self: Arc<Self>) {
        if self
            .wake_state
            .compare_exchange(QUEUED, POLLING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let mut future = self.future.lock().unwrap();
        if self.state().is_finished() {
            return;
        }
        if self.cancelled.load(Ordering::Acquire) {
            // A panicking user destructor must not poison the executor mutex.
            let _ = catch_unwind(AssertUnwindSafe(|| drop(future.take())));
            self.finish(
                Err(Error::new("async.join", "task cancelled")),
                TaskState::Cancelled,
            );
            return;
        }
        self.state
            .store(TaskState::Running as u8, Ordering::Release);
        let waker = Waker::from(self.clone());
        TASK.set(Some(self.id));
        let polled = catch_unwind(AssertUnwindSafe(|| {
            future
                .as_mut()
                .unwrap()
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
        }));
        TASK.set(None);
        if self.cancelled.load(Ordering::Acquire) {
            let _ = catch_unwind(AssertUnwindSafe(|| drop(polled)));
            // A panicking user destructor must not poison the executor mutex.
            let _ = catch_unwind(AssertUnwindSafe(|| drop(future.take())));
            self.finish(
                Err(Error::new("async.join", "task cancelled")),
                TaskState::Cancelled,
            );
        } else {
            match polled {
                Ok(Poll::Pending) => {
                    self.state
                        .store(TaskState::Suspended as u8, Ordering::Release);
                    drop(future);
                    self.suspend();
                }
                Ok(Poll::Ready(value)) => {
                    // A panicking user destructor must not poison the executor mutex.
                    let _ = catch_unwind(AssertUnwindSafe(|| drop(future.take())));
                    self.finish(Ok(value), TaskState::Completed);
                }
                Err(_) => {
                    // A panicking user destructor must not poison the executor mutex.
                    let _ = catch_unwind(AssertUnwindSafe(|| drop(future.take())));
                    self.finish(
                        Err(Error::new("async.join", "task panicked")),
                        TaskState::Failed,
                    );
                }
            }
        }
    }
}
impl<T: Send + 'static> Wake for Core<T> {
    fn wake(self: Arc<Self>) {
        self.enqueue();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.enqueue();
    }
}

/// Single-consumer result handle. Dropping a handle detaches the task.
pub struct Task<T: Send + 'static> {
    core: Arc<Core<T>>,
}
impl<T: Send + 'static> std::fmt::Debug for Task<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Task")
            .field("id", &self.id())
            .field("state", &self.state())
            .finish()
    }
}
impl<T: Send + 'static> Task<T> {
    /// Compatibility helper; all calls share a bounded global pool.
    pub fn spawn(function: impl FnOnce() -> T + Send + 'static) -> Self {
        static DEFAULT: OnceLock<Runtime> = OnceLock::new();
        DEFAULT
            .get_or_init(|| {
                Runtime::new(thread::available_parallelism().map_or(1, usize::from))
                    .expect("create async runtime")
            })
            .spawn(async move { function() })
    }
    pub fn id(&self) -> u64 {
        self.core.id
    }
    pub fn state(&self) -> TaskState {
        self.core.state()
    }
    pub fn is_finished(&self) -> bool {
        self.state().is_finished()
    }
    /// Inspect a terminal failure without consuming the result handle.
    pub fn failure(&self) -> Option<Error> {
        self.core
            .completion
            .lock()
            .unwrap()
            .result
            .as_ref()
            .and_then(|result| result.as_ref().err().cloned())
    }
    pub fn schedule(&self) {
        self.core.enqueue();
    }
    /// Nonblocking request; cancellation takes effect between polls.
    pub fn cancel(&self) {
        self.core.cancelled.store(true, Ordering::Release);
        self.schedule();
    }
    /// Blocking wait for use outside polling workers. Dormant tasks are scheduled.
    pub fn join(self) -> Result<T> {
        if current_worker().is_some() {
            return Err(Error::new(
                "async.join",
                "blocking join inside worker; await the task instead",
            ));
        }
        self.schedule();
        let mut completion = self.core.completion.lock().unwrap();
        loop {
            if let Some(result) = completion.result.take() {
                return result;
            }
            completion = self.core.completed.wait(completion).unwrap();
        }
    }
}
impl<T: Send + 'static> Future for Task<T> {
    type Output = Result<T>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.schedule();
        let mut completion = self.core.completion.lock().unwrap();
        if let Some(result) = completion.result.take() {
            return Poll::Ready(result);
        }
        assert!(!self.is_finished(), "task polled after completion");
        completion.waiter = Some(cx.waker().clone());
        Poll::Pending
    }
}

pub async fn yield_now() {
    let mut yielded = false;
    std::future::poll_fn(move |cx| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await
}

/// Waits cooperatively for every task, retaining each result in input order.
/// All tasks are scheduled before waiting, including dormant tasks.
pub async fn join_all<T: Send + 'static>(
    tasks: impl IntoIterator<Item = Task<T>>,
) -> Vec<Result<T>> {
    let tasks = tasks.into_iter().collect::<Vec<_>>();
    for task in &tasks {
        task.schedule();
    }
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        results.push(task.await);
    }
    results
}
