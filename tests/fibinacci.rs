use heap_master::{Executor, Spawner};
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
