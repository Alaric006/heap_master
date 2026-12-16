use heap_master_macro::heapify;

#[heapify]
fn fibonacci(n: u32) -> u32 {
    match n {
        n @ (0 | 1) => n,
        _ => heap_call!(fibonacci(n - 1)) + heap_call!(fibonacci(n - 2)),
    }
}

#[test]
fn test_fibonacci() {
    assert_eq!(fibonacci(2), 1);
}
