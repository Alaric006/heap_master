//! # Quickstart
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
//! Unfortunately, given a large enough input, the chain of recursive calls to ``count()`` will overflow the stack! We can prevent this using the ``#[heapify]`` macro!
//!
//! ```rust
//! # #[cfg(feature = "macros")]
//! # fn main() {
//! use heap_master::heapify;
//! #[heapify]
//! fn count(n: i32) -> i32 {
//!     if n == 0 {
//!         return 0;
//!     }
//!     1 + heap_call!(count(n - 1))
//! }
//!
//! assert_eq!(200, count(200));
//! # }
//! # #[cfg(not(feature = "macros"))]
//! # fn main() {}
//! ```
//! To prevent stack overflows:
//!
//! 1. Add the ``#[heapify]`` attribute macro above the function definition
//! 1. Wrap each __recursive__ call with ``heap_call!(..)``. Any function you call using ``heap_call!`` __must__ be annotated with ``#[heapify]``.
//! # Inner workings
//! After macros are invoked, the code snippet translates to something that looks like this:
//!
//! ```rust
//! use heap_master::{Executor, Spawner};
//! async fn count_async_heap(n: i32, spawner: Spawner<'_>) -> i32 {
//!    if n == 0 {
//!        return 0;
//!    };
//!    1 + unsafe { spawner.heapify(count_async_heap(n - 1, spawner.clone())).await }
//! }
//!
//! fn count(n: i32) -> i32 {
//!    let mut executor = Executor::new();
//!    let spawner = executor.spawner();
//!    let root = count_async_heap(n, spawner);
//!    executor.execute(root)
//! }
//! assert_eq!(200, count(200))
//! ```
//!
//! The ``#[heapify]`` and ``heap_call!`` macros translate to this more verbose output.
//! The most striking feature at first glance is the ``async`` function. How does ``async`` make a stack-safe execution?
//! The ``async`` keyword tells the compiler to automatically split the code into segments bounded by ``await``s. Each async function returns a ``Future`` struct, which only makes progress when polled by an executor ([`Executor`] for this library). Because ``Future`` is a struct, we can store these structs on the heap. [`Spawner::heapify`] adds the future to the [`Executor`]'s storage in a structure (stored on the heap) that ressembles the call-stack.
//!
//! ## Why unsafe?
//! The nesting of futures being added by [`Spawner::heapify`] to its [`Executor`]'s call stack are beyond the Rust's borrow checker's ability to validate.
//! As such, we use unsafe code to give the futures returned by ``Spawner.heapify`` a lifetime long enough for the compiler to be satisfied.
//! When a future returned by heapify is awaited immediately (as makes sense when translating a function call) this is perfectly safe!
//! However, from Rust's perspective, this is a normal future; the artificially lenient lifespan could allow for use-after-free scenarios in some more contrived scenarios. Because ``heap_call!`` generates code that __immediately__ awaits any future, it is, to the best of our knowledge, 100% sound. For this reason as well as conciseness, we recommend using ``#[heapify]`` and ``heap_call!`` over writing the stack-safe code yourself with ``Executor`` and ``Spawner``.
//! # Transforming Functions to Stack Safety Manually
//! While we recommend making functions stack-safe using ``#[heapify]`` (see [quickstart](#Quickstart)), we're happy that you're curious enough to try to writing the code manually! Following these steps (which are the same as our macro) will get you to stack safety.
//! 1. Make the function async.
//! 1. Add ``spawner: Spawner<'_>`` as a parameter. You may need to state lifetimes explicitly, as adding another lifetime may break Rust's lifetime ellision rules in certain cases.
//! 1. Wrap every recursive call in ``unsafe { spawner.heapify(..).await }``, making sure to pass ``spawner.clone()`` as an argument.
//! 1. Create the synchronous wrapper function following the template above: create an ``Executor``, get it's ``Spawner``, start the recursive call-chain, passing the root future to ``execute``.
//!
//! These are the same steps followed by the macro.
//!
//! # Limitations
// The heap_master process to making stack-safe recursive functions is flexible and works in the vast majority of cases. Notably, heap_master works on methods and mutual recursion (f calls g calls f). That being said, there are some fundamental limitations to the approach.
//! ## Closures
//! Closures are the biggest pain-point when using heap_master, as they appear quite frequently in idiomatic Rust.
//! Because the vast majority of closures are synchronous, and [`Spawner::heapify`] requires an async environment, we cannot support calls inside of closures.
//! To be clear, this is only an issue if you would like to use [`Spawner::heapify`] or ``heap_call!`` inside of a closure. Functions that use closures and ``heap_call!`` or [`Spawner::heapify`] (but not inside the closures) are completly fine.
//!
//! ## Const functions
//! Rust does not currently support polling futures while evaluating compile-time constants, so we cannot support const functions.
//!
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
/// See crate-level documentation or [`Executor::execute()`] for an example.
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
    /// async fn unsafe_factorial(n: u32) -> u32 {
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
