//! A small task abstraction backed by native threads.

use crate::{Error, Result};

#[derive(Debug)]
pub struct Task<T>(std::thread::JoinHandle<T>);

impl<T: Send + 'static> Task<T> {
    pub fn spawn(function: impl FnOnce() -> T + Send + 'static) -> Self {
        Self(std::thread::spawn(function))
    }

    pub fn join(self) -> Result<T> {
        self.0
            .join()
            .map_err(|_| Error::new("async.join", "task panicked"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_returns_its_value() {
        assert_eq!(Task::spawn(|| 21 * 2).join().unwrap(), 42);
    }

    #[test]
    fn task_panic_is_reported_as_an_error() {
        let error = Task::spawn(|| panic!("worker failed")).join().unwrap_err();
        assert_eq!(error, Error::new("async.join", "task panicked"));
    }
}
