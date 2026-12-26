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
const NUM: i32 = 5000000;

#[test]
fn recursive_overflows() {
    if std::env::var("RUN_OVERFLOW").is_ok() {
        let n = count_recursive(NUM);
        assert_eq!(n, NUM);
        return;
    }

    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new(exe)
        .env("RUN_OVERFLOW", "1")
        .args(["--exact", "recursive_overflows", "--nocapture"])
        .output()
        .expect("Failed to execute subprocess");

    assert!(
        !output.status.success(),
        "If you failed this test, then the stack DID NOT overflow when expected to. Do you have a ginormous stack size? Lower the stack size to something reasonable (~8MB) for the stack to overflow. The stack MUST overflow here to ensure that the heapified aproach is actually preventing overflows."
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("stack overflow"),
        "Expected stack overflow, got: {stderr}."
    );
}

#[test]
fn overflow_protection() {
    // Large enough to cause an overflow on any reasonable system
    let iter_result = count_iter(NUM);
    assert_eq!(NUM, iter_result);
}
