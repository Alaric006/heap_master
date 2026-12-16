use heap_master_macro::heapify;

#[heapify]
fn count_1(n: u32) -> u32 {
    match n {
        0 => 0,
        _ => 1 + heap_call!(count_2(n - 1)),
    }
}

#[heapify]
fn count_2(n: u32) -> u32 {
    match n {
        0 => 0,
        _ => 1 + heap_call!(count_1(n - 1)),
    }
}

#[test]
fn test_mutual_count() {
    assert_eq!(100, count_1(100));
}
