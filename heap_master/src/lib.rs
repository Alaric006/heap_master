//! # Overview
//!
//! This library provides a simple solution to preventing stack overflows via a lightweight, single-threaded, asynchronous runtime that stores split code sections on the heap. But how does ``async`` code help with stack safety?
//! ``async`` automatically splits the code into segments. This is necessary to provide pause points to switch between code tasks.
//! Most asynchronous libraries take advantage of this feature to pause the current segment and execute other code during I/O intensive operations.
//! Instead, this library uses ``async`` to break down large function call trees into segments that may safely be executed without fear of blowing up the stack.
//! # Practical Usage
//! The previous sectoin provided helpful context to understand how to best use this library, but was predominantly abstract. Let's walk through an example to get a feel for the library!
//!
//! ### Recursive Counting
//!
//! Let us begin with a simple counting function:
//! ```rust
//! fn count(n: i32) -> i32 {
//!    if n == 0 {
//!            return 0;
//!    };
//!    1 + count(n - 1)
//! }
//! assert_eq!(count(500), 500);
//! ```
//! While transparently an asinine example, pretend for an instant that ``count()`` was a critical function.
//! Unfortunately, given a large enough number, the chain of recursive calls to ``count()`` would overflow the stack! How do we prevent this?
//!
//! ### Stack Safe Counting
//!
//! ```rust
//! use heap_master::{Executor, Spawner};
//! async fn count_async(n: i32, spawner: Spawner<'_>) -> i32 {
//!    if n == 0 {
//!        return 0;
//!    };
//!    1 + spawner.heapify(count_async(n - 1, spawner.clone())).await
//! }
//!
//! fn count_iter(n: i32) -> i32 {
//!    let mut executor = Executor::new();
//!    let spawner = executor.spawner();
//!    let root = count_async(n, spawner);
//!    executor.execute(root)
//! }
//!
//! assert_eq!(count_iter(500), 500);
//! ```
//! ``count_async()`` is very nearly the same as our basic count(), except for the last line!
//! The call to ``spawner.heapify()`` moves the future returned by ``count_async(..)`` onto the Executor's worklist (stored on the heap).
//! The computational cost of calling ``spawner.clone()`` is minimal as spawner wraps an ``Rc<..>`` type. ``count_iter()`` is a normal, non-asynchronous function that initializes the asynchronous runtime and calls it to execute the heapified version.
//! In detail:
//! - `Executor::new()` instantiates the single-threaded asynchronous runtime that executes the recursive operation.
//! - ``executor.get_spawner()`` returns a handle with the ability to add futures to the executor's worklist.
//! - count_async(..) immediately returns a future that promises to execute the entirety of count(n).
//! - ``executor.run_task(root)`` calls the runtime to execute the given future.
//! # Transforming methods to Stack Safety
//! This example above demonstrates the transformation to stack safe code.
//! In the future we would like to automate this process through a macro.
//! However, for the time being, the following procedure will get you all the way to stack safety:
//! 1. Identify the function(s) that take part in the stack overflow chain.
//! 1. Identify the root (initiating) function call of the chain.
//! 1. Add a ``Spawner<'_>`` parameter to every complicit function.
//! 1.  Wrap each recursive (or mutually recursive) call with ``spawner.heapify(recursive_func(.., spawner.clone())).await``

#[cfg(feature = "macros")]
pub use heap_master_macro::heapify;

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
pub fn no_op_waker() -> Waker {
    Waker::from(Arc::new(ThreadWaker()))
}

/// Uses shared memory ``Option<T>`` to coordinate with executor whether future is ready or not.
pub struct HeapFuture<T>(Rc<RefCell<Option<T>>>);
impl<T> Future for HeapFuture<T> {
    type Output = T;

    fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        match self.0.borrow_mut().take() {
            Some(v) => Poll::Ready(v),
            None => Poll::Pending,
        }
    }
}

type BoxedTask<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;
type SharedTaskList<'a> = Rc<RefCell<Vec<BoxedTask<'a>>>>;

/// Runtime designed to execute computebound recursive functions that may overflow the stack.
/// Drives forward execution of "heapified" futures; mantains a heap-stored (for stackoverflow safety) worklist of such futures whose execution semantics ressembles the stack.
/// Use [`Executor::spawner`] to access a handle that pushes to this list.
/// Any practical usage of Executor is entagled with [`Spawner`].
/// See crate-level documentation or [`Executor::execute()`]for an example.
pub struct Executor<'a> {
    work_list: Vec<BoxedTask<'a>>,
    accumulated: SharedTaskList<'a>,
}

impl<'a> Executor<'a> {
    /// Executes a future to completion using a single-thread, returning the future's result.
    /// Designed to execute compute-bound tasks, NOT I/O operations as typical for most other asynchronous libraries.
    /// ```rust
    /// use heap_master::{Executor, Spawner};
    ///
    ///	async fn unsafe_factorial(n: u32) -> u32 {
    ///        match n {
    ///         0 | 1 => 1,
    ///         // async recursion requires some form of indirection i.e [`Box::pin()`]
    ///         _ => n * Box::pin(unsafe_factorial(n - 1)).await,
    ///        }
    /// }
    ///
    /// let mut executor = Executor::new();
    /// let spawner = executor.spawner();
    /// // Using [`Executor`] alone doesn't gurantee stack safety. This line will execute correctly, but could still overflow!
    /// let unsafe_result = executor.execute(unsafe_factorial(5));
    /// assert_eq!(unsafe_result, 120);
    /// async fn safe_factorial(n: u32, spawner: Spawner<'_>) -> u32 {
    ///     match n {
    ///         0 | 1 => 1,
    ///         _ => n * spawner.heapify(safe_factorial(n - 1, spawner.clone())).await,
    ///     }
    /// }
    /// // Reusing executor is perfectly safe.
    /// // Only in conjuction with proper use of spawner.heapify() will a function be made stack safe.
    /// let safe_result = executor.execute(safe_factorial(5, executor.spawner()));
    /// assert_eq!(safe_result, 120);
    ///
    /// ```
    pub fn execute<T: 'a>(&mut self, root: impl Future<Output = T>) -> T {
        let mut root = pin!(root);
        let waker = no_op_waker();
        let mut fut_ctx = Context::from_waker(&waker);

        loop {
            if let Poll::Ready(root_val) = root.as_mut().poll(&mut fut_ctx) {
                return root_val;
            }
            self.append_accumulated();
            self.execute_work_stack();
        }
    }

    // Executes all tasks in the work_stack in calling order
    fn execute_work_stack(&mut self) {
        let waker = no_op_waker();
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
                            self.append_accumulated();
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

    /// Appends ``accumulated`` to ``work_stack``
    fn append_accumulated(&mut self) {
        let mut accumulated = self.accumulated.borrow_mut();
        self.work_list.append(accumulated.deref_mut());
    }

    /// Returns the [`Spawner`] object for this [`Executor`].
    pub fn spawner(&self) -> Spawner<'a> {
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

/// An object that shifts future storage from the stack to heap by appending to its [`Executor`]'s worklist.
/// Pass as an argument to all recursive methods in the chain that you would like to "heapify".
/// Calling [`Clone::clone()`] is a trivial operation that only increments a reference counter.
#[derive(Clone)]
pub struct Spawner<'a>(SharedTaskList<'a>);

impl<'a> Spawner<'a> {
    /// Moves future onto its owning [`Executor`]'s workstack, returning a lightweight future handle that resolves once the heap-shifted future is executed.
    /// All [`HeapFuture`]s returned by a call to [`Spawner::heapify()`] can **only** be driven by the [`Executor`] that owns this [`Spawner`].
    ///
    /// # Examples
    /// ```rust
    /// use heap_master::{Executor, Spawner};
    /// async fn count(n: u32, spawner: Spawner<'_>) -> u32 {
    ///     match n {
    ///            0 => 0,
    ///            _ => 1 + spawner.heapify(count(n - 1, spawner.clone())).await,
    ///        }
    /// }
    /// let mut executor = Executor::new();
    /// let spawner = executor.spawner();
    /// let result = executor.execute(count(100, spawner.clone()));
    /// // This will work
    /// assert_eq!(result, 100)
    /// // This would not
    /// // let new_executor = Executor::new();
    /// // let new_result = new_executor.execute(count(100, spawner.clone()));
    /// ```
    pub fn heapify<'b, T: 'b>(&self, future: impl Future<Output = T> + 'b) -> HeapFuture<T> {
        let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
        let write_slot = slot.clone();
        let erased = async move {
            *write_slot.borrow_mut() = Some(future.await);
        };
        let task: BoxedTask<'b> = Box::pin(erased);
        // Safety: the execution semantics gurantee that this future will survive long enough.
        let task: BoxedTask<'a> = unsafe { std::mem::transmute(task) };
        self.0.borrow_mut().push(task);
        HeapFuture(slot)
    }
}
