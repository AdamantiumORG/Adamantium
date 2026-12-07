use super::{Runtime, Task};
use crate::{Error, Result};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

type WaiterId = u64;
struct State<T> {
    messages: VecDeque<T>,
    capacity: Option<usize>,
    senders: usize,
    receivers: usize,
    closed: bool,
    next_id: WaiterId,
    sending: HashMap<WaiterId, Waker>,
    receiving: HashMap<WaiterId, Waker>,
}
impl<T> State<T> {
    fn register(waiters: &mut HashMap<WaiterId, Waker>, id: WaiterId, waker: &Waker) {
        waiters.insert(id, waker.clone());
    }
    fn id(&mut self) -> WaiterId {
        self.next_id += 1;
        self.next_id
    }
    fn close(&mut self) -> Vec<Waker> {
        self.closed = true;
        self.sending
            .drain()
            .chain(self.receiving.drain())
            .map(|(_, w)| w)
            .collect()
    }
}
fn wake(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}

/// MPMC queue. `None` is unbounded; a positive capacity applies backpressure.
/// Messages are moved, never copied or borrowed across worker boundaries.
pub fn channel<T: Send + 'static>(capacity: Option<usize>) -> Result<(Sender<T>, Receiver<T>)> {
    if capacity == Some(0) {
        return Err(Error::new("async.channel", "capacity must be positive"));
    }
    let state = Arc::new(Mutex::new(State {
        messages: VecDeque::new(),
        capacity,
        senders: 1,
        receivers: 1,
        closed: false,
        next_id: 0,
        sending: HashMap::new(),
        receiving: HashMap::new(),
    }));
    Ok((
        Sender {
            state: state.clone(),
        },
        Receiver { state },
    ))
}
#[derive(Debug, Eq, PartialEq)]
pub enum TrySendError<T> {
    Full(T),
    Closed(T),
}

pub struct Sender<T: Send + 'static> {
    state: Arc<Mutex<State<T>>>,
}
pub struct Receiver<T: Send + 'static> {
    state: Arc<Mutex<State<T>>>,
}
impl<T: Send + 'static> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.state.lock().unwrap().senders += 1;
        Self {
            state: self.state.clone(),
        }
    }
}
impl<T: Send + 'static> Clone for Receiver<T> {
    fn clone(&self) -> Self {
        self.state.lock().unwrap().receivers += 1;
        Self {
            state: self.state.clone(),
        }
    }
}
impl<T: Send + 'static> Sender<T> {
    /// Immediate send, returning ownership of the message on backpressure or closure.
    pub fn try_send(&self, value: T) -> std::result::Result<(), TrySendError<T>> {
        let mut state = self.state.lock().unwrap();
        if state.closed {
            return Err(TrySendError::Closed(value));
        }
        if state
            .capacity
            .is_some_and(|capacity| state.messages.len() >= capacity)
        {
            return Err(TrySendError::Full(value));
        }
        state.messages.push_back(value);
        let wakers = state.receiving.drain().map(|(_, w)| w).collect();
        drop(state);
        wake(wakers);
        Ok(())
    }

    pub fn send(&self, value: T) -> SendFuture<T> {
        let id = self.state.lock().unwrap().id();
        SendFuture {
            _owner: self.clone(),
            state: self.state.clone(),
            id,
            value: Some(value),
        }
    }
    /// Reject new sends; queued messages remain available to receivers.
    pub fn close(&self) {
        let wakers = self.state.lock().unwrap().close();
        wake(wakers);
    }
}
impl<T: Send + 'static> Receiver<T> {
    pub fn receive(&self) -> Receive<T> {
        let id = self.state.lock().unwrap().id();
        Receive {
            _owner: self.clone(),
            state: self.state.clone(),
            id,
        }
    }
    pub fn close(&self) {
        let wakers = self.state.lock().unwrap().close();
        wake(wakers);
    }
}
impl<T: Send + 'static> Drop for Sender<T> {
    fn drop(&mut self) {
        let wakers = {
            let mut state = self.state.lock().unwrap();
            state.senders -= 1;
            if state.senders == 0 {
                state.close()
            } else {
                Vec::new()
            }
        };
        wake(wakers);
    }
}
impl<T: Send + 'static> Drop for Receiver<T> {
    fn drop(&mut self) {
        let (wakers, messages) = {
            let mut state = self.state.lock().unwrap();
            state.receivers -= 1;
            if state.receivers == 0 {
                (state.close(), std::mem::take(&mut state.messages))
            } else {
                (Vec::new(), VecDeque::new())
            }
        };
        wake(wakers);
        drop(messages);
    }
}

/// Dropping a pending send retracts its waiter and drops its unsent message.
pub struct SendFuture<T: std::marker::Send + 'static> {
    _owner: Sender<T>,
    state: Arc<Mutex<State<T>>>,
    id: WaiterId,
    value: Option<T>,
}
impl<T: std::marker::Send + 'static> Unpin for SendFuture<T> {}
impl<T: std::marker::Send + 'static> Future for SendFuture<T> {
    type Output = Result<()>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut state = this.state.lock().unwrap();
        if state.closed {
            state.sending.remove(&this.id);
            return Poll::Ready(Err(Error::new("async.send", "channel closed")));
        }
        if state
            .capacity
            .is_some_and(|capacity| state.messages.len() >= capacity)
        {
            State::<T>::register(&mut state.sending, this.id, cx.waker());
            return Poll::Pending;
        }
        state
            .messages
            .push_back(this.value.take().expect("send polled after completion"));
        state.sending.remove(&this.id);
        let wakers = state.receiving.drain().map(|(_, w)| w).collect();
        drop(state);
        wake(wakers);
        Poll::Ready(Ok(()))
    }
}
impl<T: std::marker::Send + 'static> Drop for SendFuture<T> {
    fn drop(&mut self) {
        self.state.lock().unwrap().sending.remove(&self.id);
    }
}
pub struct Receive<T: std::marker::Send + 'static> {
    _owner: Receiver<T>,
    state: Arc<Mutex<State<T>>>,
    id: WaiterId,
}
impl<T: std::marker::Send + 'static> Future for Receive<T> {
    type Output = Result<Option<T>>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.state.lock().unwrap();
        if let Some(value) = state.messages.pop_front() {
            state.receiving.remove(&self.id);
            let wakers = state.sending.drain().map(|(_, w)| w).collect();
            drop(state);
            wake(wakers);
            return Poll::Ready(Ok(Some(value)));
        }
        if state.closed {
            state.receiving.remove(&self.id);
            return Poll::Ready(Ok(None));
        }
        State::<T>::register(&mut state.receiving, self.id, cx.waker());
        Poll::Pending
    }
}
impl<T: std::marker::Send + 'static> Drop for Receive<T> {
    fn drop(&mut self) {
        self.state.lock().unwrap().receiving.remove(&self.id);
    }
}

/// One serial mailbox executor with exclusively owned state, multiplexed on the pool.
/// The listener is synchronous and must return promptly. Replies use explicit channels.
pub struct Actor<M: std::marker::Send + 'static> {
    sender: Sender<M>,
    task: Task<()>,
}
impl<M: std::marker::Send + 'static> Actor<M> {
    pub fn spawn<S, F>(
        runtime: &Runtime,
        capacity: Option<usize>,
        mut state: S,
        mut listener: F,
    ) -> Result<Self>
    where
        S: std::marker::Send + 'static,
        F: FnMut(&mut S, M) + std::marker::Send + 'static,
    {
        let (sender, receiver) = channel(capacity)?;
        let task = runtime.spawn(async move {
            while let Some(message) = receiver.receive().await.expect("receive mailbox") {
                listener(&mut state, message);
                super::yield_now().await;
            }
        });
        Ok(Self { sender, task })
    }
    pub fn sender(&self) -> Sender<M> {
        self.sender.clone()
    }
    pub fn state(&self) -> super::TaskState {
        self.task.state()
    }
    pub fn cancel(&self) {
        self.task.cancel();
    }
    /// Closes the mailbox, drains accepted messages, and awaits the listener task.
    pub async fn shutdown(self) -> Result<()> {
        self.sender.close();
        self.task.await
    }
}
