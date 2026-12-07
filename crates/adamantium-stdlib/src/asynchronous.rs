//! Cooperative host executor. Generated Adamantium heap values are not supported.
//!
//! Host data cannot borrow a caller's stack:
//! ```compile_fail
//! use adamantium_stdlib::asynchronous::Runtime;
//! let runtime = Runtime::new(1).unwrap();
//! let text = String::from("owned by caller");
//! runtime.spawn(async { text.len() });
//! ```
//! Non-thread-safe mutable aliases cannot cross the worker boundary:
//! ```compile_fail
//! use adamantium_stdlib::asynchronous::Runtime;
//! use std::{cell::RefCell, rc::Rc};
//! let runtime = Runtime::new(1).unwrap();
//! let shared = Rc::new(RefCell::new(0));
//! runtime.spawn(async move { *shared.borrow_mut() += 1; });
//! ```
//!
//! Futures and their results must own `Send + 'static` data. A poll must return
//! promptly; blocking work blocks a pool worker. See `docs/async-runtime.md`.

#![doc = include_str!("../../../docs/language/async.md")]

mod channel;
mod executor;
mod timer;

pub use channel::{Actor, Receiver, Sender, TrySendError, channel};
pub use executor::{Runtime, Task, TaskState, current_task, current_worker, join_all, yield_now};
pub use timer::Sleep;
