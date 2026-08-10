use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

type BoxedTask<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;

pub struct Join<T>(Rc<RefCell<Option<T>>>);

impl<T> Future for Join<T> {
    type Output = T;

    fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        match self.0.borrow_mut().take() {
            Some(v) => Poll::Ready(v),
            None => Poll::Pending,
        }
    }
}

pub struct Executor<'a> {
    work_list: RefCell<VecDeque<BoxedTask<'a>>>,
}

impl<'a> Executor<'a> {
    pub fn run_task<T: 'a>(&self, root: impl Future<Output = T>) -> T {
        let mut root = pin!(root);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut fut_ctx = Context::from_waker(&waker);

        loop {
            if let Poll::Ready(root_val) = root.as_mut().poll(&mut fut_ctx) {
                return root_val;
            }

            loop {
                let popped = self.work_list.borrow_mut().pop_front();
                let Some(mut task) = popped else { break };
                if task.as_mut().poll(&mut fut_ctx).is_pending() {
                    self.work_list.borrow_mut().push_back(task);
                }
            }
        }
    }

    pub fn new() -> Self {
        Self {
            work_list: RefCell::new(VecDeque::new()),
        }
    }
}

impl<'a> Default for Executor<'a> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct Spawner<'a>(Rc<Executor<'a>>);

impl<'a> Spawner<'a> {
    pub fn heapify<T: 'a>(&self, future: impl Future<Output = T> + 'a) -> Join<T> {
        let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
        let write_slot = slot.clone();
        let erased_future = async move {
            let result = future.await;
            *write_slot.borrow_mut() = Some(result);
        };
        self.0
            .work_list
            .borrow_mut()
            .push_back(Box::pin(erased_future));
        Join(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic() {
        fn count_recursive(n: i32) -> i32 {
            if n == 0 {
                return 0;
            };
            1 + count_recursive(n - 1)
        }

        async fn count_async(n: i32, spawner: Spawner<'_>) -> i32 {
            if n == 0 {
                return 0;
            };
            1 + spawner.heapify(count_async(n - 1, spawner.clone())).await
        }

        fn count_iter(n: i32) -> i32 {
            let executor = Rc::new(Executor::new());
            let spawner = Spawner(executor.clone());
            let root = count_async(n, spawner.clone());
            executor.run_task(root)
        }
        let recur_result = count_recursive(5000);
        let iter_result = count_iter(5000);
        assert_eq!(recur_result, iter_result);
    }
}
