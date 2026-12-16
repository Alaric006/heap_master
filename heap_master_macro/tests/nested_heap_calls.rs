use heap_master_macro::heapify;
#[heapify]
fn count(n: u32) -> u32 {
    match n {
        0 => 0,
        n => heap_call!(count(n - 1)) + 1,
    }
}

#[heapify]
fn double_count(n: u32) -> u32 {
    heap_call!(count(heap_call!(count(n)) + heap_call!(count(n))))
}

#[test]
fn nested_heap_call_test() {
    assert_eq!(200, double_count(100));
}

struct Node(u32);

impl Node {
    #[heapify]
    fn child(&self) -> Node {
        Node(self.0 - 1)
    }

    #[heapify]
    fn depth(&self) -> u32 {
        match self.0 {
            0 => 0,
            _ => heap_call!(heap_call!(self.child()).depth()) + 1,
        }
    }
}

#[test]
fn nested_receiver_heap_call_test() {
    assert_eq!(100, Node(100).depth());
}
