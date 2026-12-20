//! # Overview
//!
//! This library provides a simple solution to preventing stack overflows via a lightweight, single-threaded, asynchronous runtime that stores split code sections on the heap. But how does ``async`` code help with stack safety?
//! ``async`` automatically splits the code into segments. This is necessary to provide pause points to switch between code tasks.
//! Most asynchronous libraries take advantage of this feature to pause the current segment and execute other code during I/O intensive operations.
//! Instead, this library uses ``async`` to break down large function call trees into segments that may safely be executed without fear of blowing up the stack.
//! # Practical Usage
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
//! Pretend for an instant that ``count()`` was a critical function.
//! Unfortunately, given a large enough input, the chain of recursive calls to ``count()`` would overflow the stack! How do we prevent this?
//!
//! ### Stack Safe Counting
//!
//! ```rust
//! use heap_master::{Executor, Spawner};
//! async fn count_async(n: i32, spawner: Spawner<'_>) -> i32 {
//!    if n == 0 {
//!        return 0;
//!    };
//!    1 + unsafe { spawner.heapify(count_async(n - 1, spawner.clone())).await }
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
//! Making a function stack safe follows a simple set of steps that is repeatable across every function.
//! 1. Make the function async.
//! 1. Add ``spawner: Spawner<'_>`` as a parameter.
//! 1. Wrap every recursive call in `` spawner.heapify(..).await``, making sure to pass ``spawner.clone()`` as an argument.
//! 1. Create the synchronous wrapper function following the template above.
//!
//! Because these steps are so consistent, we have created a macro (not yet stable) to automate the process!
//! Add the ``#[heapify]`` attribute macro to your recursive function and wrap each recursive call with ``heap_call!(..)``.
//! ```rust
//! # #[cfg(feature = "macros")]
//! # mod example {
//! use heap_master::heapify;
//! #[heapify]
//! fn count(n: i32) -> i32 {
//!     if n == 0 {
//!         return 0;
//!     }
//!     1 + heap_call!(count(n - 1))
//! }
//! # }
//! ```
//!
//! # Limitations
// The heap_master process to making stack-safe recursive functions is flexible and works in the vast majority of cases. Notably, heap_master works on methods and mutual recursion (f calls g calls f). That being said, there are some fundamental limitations to the approach.
//! ## Closures
//! Closures are the biggest pain-point when using heap_master, as they appear quite frequently in idiomatic Rust.
//! Because the vast majority of functions are non-async, and spawner.heapify() requires an async environment, we cannot support calls inside of closures.
//! To be clear, this is only an issue if you would like to use ``spawner.heapify`` or ``heap_call!`` inside of a closure. Functions that use closures and ``heap_call!`` or ``spawner.heapify`` (but not inside the closures) are completly fine.
//!
//! ## Const functions
//! Rust does not currently support polling futures while evaluating compile-time constants, so we cannot support const functions.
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
    ///         _ => n * unsafe { spawner.heapify(safe_factorial(n - 1, spawner.clone())).await },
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
    ///            _ => 1 + unsafe { spawner.heapify(count(n - 1, spawner.clone())).await },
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
    /// # Safety
    /// Futures returned by heapify() must be awaited immediately.
    pub unsafe fn heapify<'b, T: 'b>(&self, future: impl Future<Output = T> + 'b) -> HeapFuture<T> {
        let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
        let write_slot = slot.clone();
        let erased = async move {
            *write_slot.borrow_mut() = Some(future.await);
        };
        let task: BoxedTask<'b> = Box::pin(erased);
        let task: BoxedTask<'a> = unsafe { std::mem::transmute(task) };
        self.0.borrow_mut().push(task);
        HeapFuture(slot)
    }
}
