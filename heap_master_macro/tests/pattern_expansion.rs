use heap_master_macro::heapify;

struct Expanded {
    n: u32,
}

#[heapify]
fn expanded_count(Expanded { n }: Expanded) -> u32 {
    match n {
        0 => 0,
        n => 1 + heap_call!(expanded_count(Expanded { n: n - 1 })),
    }
}

#[test]
fn test_expanded() {
    assert_eq!(100, expanded_count(Expanded { n: 100 }));
}
