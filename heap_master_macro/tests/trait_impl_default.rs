use heap_master_macro::heapify;

#[allow(unused)]
#[derive(Clone, PartialEq, Debug)]
enum Type {
    Int,
    Float,
}

#[derive(PartialEq, Debug)]
struct TypeError(&'static str);

trait TypeCheckable {
    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        Err(TypeError("unimplemented"))
    }
}
struct Unimplemented();

impl TypeCheckable for Unimplemented {}

#[test]
fn test_trait_impl_default() {
    let unimplemented = Unimplemented();
    let ty = unimplemented.typecheck();
    assert_eq!(Err(TypeError("unimplemented")), ty);
}
