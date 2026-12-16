use heap_master_macro::heapify;

#[derive(Debug)]
struct TypeError();

#[derive(PartialEq, Clone, Debug)]
enum Type {
    Int,
    Float,
}

impl Type {
    fn typecheck(&self) -> Result<Type, TypeError> {
        Result::Ok(self.clone())
    }
}

struct BinaryOp {
    lhs: Box<Expr>,
    rhs: Box<Expr>,
}
impl BinaryOp {
    fn typecheck_recursive(&self) -> Result<Type, TypeError> {
        let left_ty = self.lhs.typecheck_recursive()?;
        let right_ty = self.rhs.typecheck_recursive()?;
        if left_ty == right_ty {
            Result::Ok(left_ty)
        } else {
            Result::Err(TypeError())
        }
    }

    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        let left_ty = heap_call!(self.lhs.typecheck())?;
        let right_ty = heap_call!(self.rhs.typecheck())?;
        if left_ty == right_ty {
            Result::Ok(left_ty)
        } else {
            Result::Err(TypeError())
        }
    }
}

struct UnaryOp {
    val: Box<Expr>,
}

impl UnaryOp {
    fn typecheck_recursive(&self) -> Result<Type, TypeError> {
        self.val.typecheck_recursive()
    }

    #[heapify]
    fn typecheck(&self) -> Result<Type, TypeError> {
        heap_call!(self.val.typecheck())
    }
}

enum Expr {
    BinaryOp(BinaryOp),
    UnaryOp(UnaryOp),
    Literal(Type),
}

impl Expr {
    pub fn typecheck_recursive(&self) -> Result<Type, TypeError> {
        match self {
            Expr::BinaryOp(binary_op) => binary_op.typecheck_recursive(),
            Expr::UnaryOp(unary_op) => unary_op.typecheck_recursive(),
            Expr::Literal(ty) => ty.typecheck(),
        }
    }

    #[heapify]
    pub fn typecheck(&self) -> Result<Type, TypeError> {
        match self {
            Expr::BinaryOp(binary_op) => heap_call!(binary_op.typecheck()),
            Expr::UnaryOp(unary_op) => heap_call!(unary_op.typecheck()),
            Expr::Literal(ty) => ty.typecheck(), // Base case: no need to heapify
        }
    }
}

#[test]
pub fn test_ast() {
    let expr = Expr::BinaryOp(BinaryOp {
        lhs: Box::new(Expr::UnaryOp(UnaryOp {
            val: Box::new(Expr::Literal(Type::Int)),
        })),
        rhs: Box::new(Expr::Literal(Type::Int)),
    });

    assert_eq!(expr.typecheck_recursive().unwrap(), Type::Int);
    assert_eq!(expr.typecheck().unwrap(), Type::Int)
}

#[test]
pub fn test_ast_2() {
    let expr = Expr::BinaryOp(BinaryOp {
        lhs: Box::new(Expr::Literal(Type::Int)),
        rhs: (Box::new(Expr::Literal(Type::Float))),
    });

    assert!(matches!(expr.typecheck_recursive(), Result::Err(_)));
    assert!(matches!(expr.typecheck(), Result::Err(_)));
}
