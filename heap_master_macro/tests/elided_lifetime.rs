use heap_master_macro::heapify;

#[heapify]
fn first_word(s: &String) -> &str {
    let bytes = s.as_bytes();

    for (i, &item) in bytes.iter().enumerate() {
        if item == b' ' {
            return &s[0..i];
        }
    }

    &s[..]
}

#[test]
fn test_elided_lifetime() {
    assert_eq!("Hello", first_word(&String::from("Hello world!")));
}

#[heapify]
fn wrapped_in_option(s: &str) -> Option<&str> {
    Some(s)
}

#[test]
fn test_nested_output() {
    assert_eq!(Some("a"), wrapped_in_option("a"));
}

#[heapify]
fn duplicated(s: &str) -> (&str, &str) {
    (s, s)
}

#[test]
fn test_multiple_outputs() {
    assert_eq!(("a", "a"), duplicated("a"));
}

struct Wrapper<'a>(&'a str);

#[heapify]
fn unwrap_str(wrapper: Wrapper<'_>) -> &str {
    wrapper.0
}

#[test]
fn test_anonymous_lifetime() {
    assert_eq!("a", unwrap_str(Wrapper("a")));
}

// The `&str`s inside `fn(..)` have their own elision scope, so only `s` should be rewritten
#[heapify]
fn apply(f: fn(&str) -> &str, s: &str) -> &str {
    f(s)
}

#[test]
fn test_fn_pointer_elision_scope() {
    assert_eq!("a", apply(|x| x, "a"));
}

impl Wrapper<'_> {
    // With `self`, the output borrows from `self` rather than from `_other`
    #[heapify]
    fn get(&self, _other: &str) -> &str {
        self.0
    }
}

#[test]
fn test_self_elision() {
    assert_eq!("a", Wrapper("a").get("b"));
}
