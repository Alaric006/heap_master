use heap_master::heapify;

#[heapify]
fn count(n: u32) -> u32 {
    match n {
        0 => 0,
        n => heap_call!(count(n - 1)) + 1,
    }
}

#[test]
fn test_macro() {
    assert_eq!(100, count(100));
}
