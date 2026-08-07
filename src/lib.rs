use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

mod heap_future {
	pub fn heapify<F: Future>(future: F) -> impl Future<Output = F::Output> {
		future
	}
}

pub struct Runtime {}
impl Runtime {
	pub fn new() -> Self {
		Runtime {}
	}
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        let mut future = pin!(future);

        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut fut_ctx = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut fut_ctx) {
                Poll::Ready(val) => {
                    return val;
                }
                Poll::Pending => thread::park(),
            }
        }
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn test_basic() {
		let runtime = Runtime::new();
		let async_future = async { 5 };
		let async_result = runtime.block_on(async_future);
		println!("The async result is {}", async_result);
		let result = 5;
		assert_eq!(async_result, result);
	}
}
