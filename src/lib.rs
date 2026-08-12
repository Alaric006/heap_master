use std::cell::RefCell;
use std::future::Future;
use std::ops::DerefMut;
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
type SharedTaskList<'a> = Rc<RefCell<Vec<BoxedTask<'a>>>>;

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
    work_list: Vec<BoxedTask<'a>>,
    accumulated: SharedTaskList<'a>,
}

impl<'a> Executor<'a> {
    pub fn run_task<T: 'a>(&mut self, root: impl Future<Output = T>) -> T {
        let mut root = pin!(root);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut fut_ctx = Context::from_waker(&waker);

        loop {
            if let Poll::Ready(root_val) = root.as_mut().poll(&mut fut_ctx) {
                return root_val;
            }
            self.merge_accumulated();
            self.drain_work_stack();
        }
    }

    pub fn drain_work_stack(&mut self) {
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut fut_ctx = Context::from_waker(&waker);
        loop {
            match self.work_list.last_mut() {
                None => break,
                Some(task) => {
                    match task.as_mut().poll(&mut fut_ctx) {
                        Poll::Ready(_) => {
                            // Remove this task, nothing left to compute in it!
                            self.work_list.pop();
                        }
                        Poll::Pending => {
                            // poll() may have generated a child future, go add that!
                            self.merge_accumulated();
                            // Case 1: Pending due to IO operation (i.e normal future) busy wait by returning back to the begining of loop
                            /* Case 2: New child future added. This will now be at the end of the work list,
                            go handle that! */
                            continue;
                        }
                    }
                }
            }
        }
    }

    /// Appends accumulated to work_list
    fn merge_accumulated(&mut self) {
        let mut accumulated = self.accumulated.borrow_mut();
        self.work_list.append(accumulated.deref_mut());
    }

    /// Returns a spawner for this executor
    /// call clone() on spawner to generate more references
    pub fn get_spawner(&self) -> Spawner<'a> {
        Spawner(self.accumulated.clone())
    }

    pub fn new() -> Self {
        Self {
            work_list: Vec::new(),
            accumulated: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

impl<'a> Default for Executor<'a> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct Spawner<'a>(SharedTaskList<'a>);

impl<'a> Spawner<'a> {
    pub fn heapify<T: 'a>(&self, future: impl Future<Output = T> + 'a) -> Join<T> {
        let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
        let write_slot = slot.clone();
        let erased_future = async move {
            let result = future.await;
            *write_slot.borrow_mut() = Some(result);
        };
        self.0.borrow_mut().push(Box::pin(erased_future));
        Join(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut executor = Executor::new();
        let spawner = executor.get_spawner();
        let root = count_async(n, spawner);
        executor.run_task(root)
    }
    #[test]
    fn basic() {
        let recur_result = count_recursive(5000);
        let iter_result = count_iter(5000);
        assert_eq!(recur_result, iter_result);
    }

    #[test]
    fn overflow_protection() {
        // Large enough to cause an overflow on any reasonable system
        let num = 5000000;
        let iter_result = count_iter(num);
        assert_eq!(num, iter_result);
        // Uncomment below lines to ensure stack overflows
        // let recur_result = count_recursive(num);
        // assert_eq!(num, recur_result);
    }

    #[test]
    fn fibonacci() {
        fn fibonacci_recursive(n: u32) -> u32 {
            match n {
                0 => 0,
                1 | 2 => 1,
                _ => fibonacci_recursive(n - 1) + fibonacci_recursive(n - 2),
            }
        }

        async fn fibonacci_async(n: u32, spawner: Spawner<'_>) -> u32 {
            match n {
                0 => 0,
                1 | 2 => 1,
                _ => {
                    spawner
                        .heapify(fibonacci_async(n - 1, spawner.clone()))
                        .await
                        + spawner
                            .heapify(fibonacci_async(n - 2, spawner.clone()))
                            .await
                }
            }
        }

        fn fibonacci_iter(n: u32) -> u32 {
            let mut executor = Executor::new();
            let spawner = executor.get_spawner();
            let root = fibonacci_async(n, spawner);
            executor.run_task(root)
        }

        let num = 10;
        let recur_result = fibonacci_recursive(num);
        let iter_result = fibonacci_iter(num);

        assert_eq!(recur_result, iter_result);
    }
}
