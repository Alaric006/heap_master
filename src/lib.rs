#![doc = include_str!("../README.md")]

use std::cell::RefCell;
use std::future::Future;
use std::ops::DerefMut;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

struct ThreadWaker();
impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {}
}

type BoxedTask<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;
type SharedTaskList<'a> = Rc<RefCell<Vec<BoxedTask<'a>>>>;

/// Uses shared memory ``Option<T>`` to coordinate with executor whether future is ready or not.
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

/// Executor is the central type of this library. With simple, algorithmic, modifications a recursive, stack-unsafe function can be translated to stack-safe code.
/// Executor is NOT tail-call optimized, and may still overflow the heap.
/// To drive execution, ``Executor`` mantains a work_list that mimics that call stack
/// The primary difference being that each segment corresponds not to a function call, but a sequential code segment deleniated by awaits.
pub struct Executor<'a> {
    work_list: Vec<BoxedTask<'a>>,
    accumulated: SharedTaskList<'a>,
}

impl<'a> Executor<'a> {
	/// Executes a future to completion using a single-thread, returning the future's result.
	/// Designed to execute compute-bound tasks, NOT I/O operations as typical for most other asynchronous libraries.
    pub fn run_task<T: 'a>(&mut self, root: impl Future<Output = T>) -> T {
        let mut root = pin!(root);
        let waker = Waker::from(Arc::new(ThreadWaker()));
        let mut fut_ctx = Context::from_waker(&waker);

        loop {
            if let Poll::Ready(root_val) = root.as_mut().poll(&mut fut_ctx) {
                return root_val;
            }
            self.merge_accumulated();
            self.drain_work_stack();
        }
    }

	// TODO: Should rename to execute_work_stack?
	// Executes all tasks in the work_stack in the order of the call stack
    fn drain_work_stack(&mut self) {
        let waker = Waker::from(Arc::new(ThreadWaker()));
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
                            // Case 1: Pending due to IO operation. Busy wait by returning back to the begining of loop.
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

/// An object that shifts future storage from the stack to heap by appending to the executor's worklist.
/// `*` Technically Spawner stores a reference to ``accumulated``, a vector which is merged into the workstack for borrow checking purposes.
#[derive(Clone)]
pub struct Spawner<'a>(SharedTaskList<'a>);

impl<'a> Spawner<'a> {

	/// Moves a future onto the Spawner's owning Executor's workstack, returning a lightweight future that resolves once the task is executed.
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
