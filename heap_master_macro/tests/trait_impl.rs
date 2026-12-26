use heap_master_macro::heapify;

#[derive(Clone, PartialEq, Debug)]
enum Type {
    Int,
    Float,
}

#[derive(PartialEq, Debug)]
struct TypeError(&'static str);

trait TypeCheckable {
    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError>;
}

struct Literal {
    ty: Type,
}

#[allow(unused)]
enum UnaryOperation {
    Negate,
}

#[allow(unused)]
struct UnaryExpr {
    op: UnaryOperation,
    expr: Box<Expr>,
}

impl TypeCheckable for UnaryExpr {
    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        heap_call!(self.expr.typecheck())
    }
}

#[allow(unused)]
enum BinaryOperation {
    Addition,
    Multiplication,
    Subtraction,
    Division,
}

#[allow(unused)]
struct BinaryExpr {
    op: BinaryOperation,
    lhs: Box<Expr>,
    rhs: Box<Expr>,
}

impl TypeCheckable for BinaryExpr {
    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        let left_ty = heap_call!(self.lhs.typecheck())?;
        let right_ty = heap_call!(self.rhs.typecheck())?;
        if left_ty == right_ty {
            Ok(left_ty)
        } else {
            Err(TypeError("lhs' type DNE rhs' type"))
        }
    }
}

#[allow(unused)]
enum Expr {
    Literal(Literal),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
}

impl TypeCheckable for Expr {
    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        match self {
            Expr::Literal(lit) => Ok(lit.ty.clone()),
            Expr::Unary(unary_expr) => heap_call!(unary_expr.typecheck()),
            Expr::Binary(binary_expr) => heap_call!(binary_expr.typecheck()),
        }
    }
}

#[test]
fn test_trait_heapify() {
    let expr = Expr::Binary(BinaryExpr {
        op: BinaryOperation::Addition,
        lhs: Box::new(Expr::Literal(Literal { ty: Type::Int })),
        rhs: Box::new(Expr::Literal(Literal { ty: Type::Int })),
    });
    let ty = expr.typecheck();
    assert_eq!(Ok(Type::Int), ty);

    let expr = Expr::Binary(BinaryExpr {
        op: BinaryOperation::Addition,
        lhs: Box::new(Expr::Literal(Literal { ty: Type::Int })),
        rhs: Box::new(Expr::Literal(Literal { ty: Type::Float })),
    });
    let ty = expr.typecheck();
    assert_eq!(Err(TypeError("lhs' type DNE rhs' type")), ty);
}
