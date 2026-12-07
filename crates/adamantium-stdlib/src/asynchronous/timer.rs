use crate::{Error, Result};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct Timers {
    entries: BTreeMap<(Instant, u64), Waker>,
    stopped: bool,
}
struct Driver {
    timers: Mutex<Timers>,
    changed: Condvar,
}
pub(super) struct Timer {
    driver: Arc<Driver>,
    thread: Mutex<Option<JoinHandle<()>>>,
}
static NEXT_TIMER: AtomicU64 = AtomicU64::new(1);
impl Timer {
    pub(super) fn new() -> Result<Arc<Self>> {
        let driver = Arc::new(Driver {
            timers: Mutex::new(Timers {
                entries: BTreeMap::new(),
                stopped: false,
            }),
            changed: Condvar::new(),
        });
        let driver_copy = driver.clone();
        let thread = thread::Builder::new()
            .name("adamantium-timer".into())
            .spawn(move || {
                let mut timers = driver_copy.timers.lock().unwrap();
                loop {
                    if timers.stopped {
                        break;
                    }
                    match timers.entries.first_key_value() {
                        None => timers = driver_copy.changed.wait(timers).unwrap(),
                        Some((&(deadline, _), _)) => {
                            let now = Instant::now();
                            if deadline <= now {
                                let (_, waker) = timers.entries.pop_first().unwrap();
                                drop(timers);
                                waker.wake();
                                timers = driver_copy.timers.lock().unwrap();
                            } else {
                                timers = driver_copy
                                    .changed
                                    .wait_timeout(timers, deadline - now)
                                    .unwrap()
                                    .0;
                            }
                        }
                    }
                }
            })
            .map_err(|error| Error::new("async.runtime", error))?;
        Ok(Arc::new(Self {
            driver,
            thread: Mutex::new(Some(thread)),
        }))
    }
    pub(super) fn shutdown(&self) {
        let wakers = {
            let mut timers = self.driver.timers.lock().unwrap();
            timers.stopped = true;
            std::mem::take(&mut timers.entries)
        };
        self.driver.changed.notify_all();
        for (_, waker) in wakers {
            waker.wake();
        }
        if let Some(thread) = self.thread.lock().unwrap().take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Timer registration is removed on drop, including task cancellation.
pub struct Sleep {
    driver: Weak<Driver>,
    key: Option<(Instant, u64)>,
}
impl Sleep {
    pub(super) fn new(timer: &Arc<Timer>, duration: Duration) -> Self {
        Self {
            driver: Arc::downgrade(&timer.driver),
            key: Instant::now()
                .checked_add(duration)
                .map(|deadline| (deadline, NEXT_TIMER.fetch_add(1, Ordering::Relaxed))),
        }
    }
}
impl Future for Sleep {
    type Output = Result<()>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(key) = self.key else {
            return Poll::Ready(Err(Error::new(
                "async.sleep",
                "duration exceeds the monotonic clock range",
            )));
        };
        let Some(driver) = self.driver.upgrade() else {
            return Poll::Ready(Err(Error::new("async.sleep", "runtime stopped")));
        };
        let mut timers = driver.timers.lock().unwrap();
        if timers.stopped {
            return Poll::Ready(Err(Error::new("async.sleep", "runtime stopped")));
        }
        if Instant::now() >= key.0 {
            timers.entries.remove(&key);
            return Poll::Ready(Ok(()));
        }
        timers.entries.insert(key, cx.waker().clone());
        driver.changed.notify_one();
        Poll::Pending
    }
}
impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(driver) = self.driver.upgrade()
            && let Some(key) = self.key
        {
            driver.timers.lock().unwrap().entries.remove(&key);
            driver.changed.notify_one();
        }
    }
}
