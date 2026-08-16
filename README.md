# Overview

This library provides a simple solution to preventing stack overflows via a lightweight, single-threaded, asynchronous runtime that stores split code sections on the heap. But how does ``async`` code help with stack safety?
``async`` automatically splits the code into segments. This is necessary to provide pause points to switch between code tasks.
Most asynchronous libraries take advantage of this feature to pause the current segment and execute other code during I/O intensive operations.
Instead, this library uses ``async`` to break down large function call trees into segments that may safely be executed without fear of blowing up the stack.
This is helpful context to understand how to best use this library, but all rather abstract. Let's walk through an example to get a feel for the library!
```rust
fn count(n: i32) -> i32 {
   if n == 0 {
           return 0;
   };
   1 + count(n - 1)
}
assert_eq!(count(500), 500);
```
While transparently an asinine example, pretend for an instant that ``count()`` was a critical function.
Unfortunately, given a large enough number, the chain of recursive calls to ``count()`` would overflow the stack! How do we prevent this?
```rust
use heap_master::{Executor, Spawner};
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

assert_eq!(count_iter(500), 500);
```
``count_async()`` is very nearly the same as our basic count(), except for the last line! The call to ``spawner.heapify()`` moves the future returned by ``count_async(..)`` onto the Executor's worklist (stored on the heap). The computational cost of calling ``spawner.clone()`` is minimal as spawner wraps an ``Rc<..>`` type. ``count_iter()`` is a normal, non-asynchronous function that initializes the asynchronous runtime and calls it to execute the heapified version. More specifically:
``Executor::new()`` instantiates the single-threaded asynchronous runtime that executes the recursive operation.
``executor.get_spawner()`` returns a handle with the ability to add futures to the executor's worklist.
count_async(..) immediately returns a future that promises to execute the entirety of count(n).
``executor.run_task(root)`` calls the runtime to execute the given future.
This example demonstrates a method made stack-safe.
In the future we would like to automate this process through a macro.
However, for the time being, following this process will get you to stack safety:
- Identify the function(s) that take part in the stack overflow chain.
- Identify the root (initiating) function call of the chain.
- Add a ``Spawner<'_>`` parameter to every complicit function.
- Wrap each recursive (or mutually recursive) call with ``spawner.heapify(recursive_func(.., spawner.clone())).await``
- Create a wrapper function following the boilerplate code in the example: initialize the executor, retrieve the spawner, and call the ``executor.run_task()`` on the root function call.
