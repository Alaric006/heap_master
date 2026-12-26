use heap_master::{Executor, Spawner};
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
    1 + unsafe { spawner.heapify(count_async(n - 1, spawner.clone())) }.await
}

fn count_iter(n: i32) -> i32 {
    let mut executor = Executor::new();
    let spawner = executor.spawner();
    let root = count_async(n, spawner);
    executor.execute(root)
}

#[test]
fn basic_recursion() {
    let recur_result = count_recursive(500);
    let iter_result = count_iter(500);
    assert_eq!(recur_result, iter_result);
}
