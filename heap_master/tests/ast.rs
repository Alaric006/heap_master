use heap_master::{Executor, Spawner};

#[derive(Debug)]
struct TypeError(&'static str);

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
    fn typecheck(&self) -> Result<Type, TypeError> {
        let left_ty = self.lhs.typecheck_recursive()?;
        let right_ty = self.rhs.typecheck_recursive()?;
        if left_ty == right_ty {
            Result::Ok(left_ty)
        } else {
            Result::Err(TypeError("Types do not match"))
        }
    }

    async fn typecheck_heap(&self, spawner: Spawner<'_>) -> Result<Type, TypeError> {
        let left_ty = spawner
            .heapify(self.lhs.typecheck_heap(spawner.clone()))
            .await?;
        let right_ty = spawner
            .heapify(self.rhs.typecheck_heap(spawner.clone()))
            .await?;
        if left_ty == right_ty {
            Result::Ok(left_ty)
        } else {
            Result::Err(TypeError("Types do not match"))
        }
    }
}

struct UnaryOp {
    val: Box<Expr>,
}

impl UnaryOp {
    fn typecheck(&self) -> Result<Type, TypeError> {
        self.val.typecheck_recursive()
    }
    async fn typecheck_heap(&self, spawner: Spawner<'_>) -> Result<Type, TypeError> {
        spawner
            .heapify(self.val.typecheck_heap(spawner.clone()))
            .await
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
            Expr::BinaryOp(binary_op) => binary_op.typecheck(),
            Expr::UnaryOp(unary_op) => unary_op.typecheck(),
            Expr::Literal(ty) => ty.typecheck(),
        }
    }

    pub async fn typecheck_heap(&self, spawner: Spawner<'_>) -> Result<Type, TypeError> {
        match self {
            Expr::BinaryOp(binary_op) => {
                spawner
                    .heapify(binary_op.typecheck_heap(spawner.clone()))
                    .await
            }
            Expr::UnaryOp(unary_op) => {
                spawner
                    .heapify(unary_op.typecheck_heap(spawner.clone()))
                    .await
            }
            Expr::Literal(ty) => ty.typecheck(), // Base case: no need to heapify
        }
    }

    pub fn typecheck_safe(&self) -> Result<Type, TypeError> {
        let mut executor = Executor::new();
        let spawner = executor.spawner();
        executor.execute(self.typecheck_heap(spawner))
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
    assert_eq!(expr.typecheck_safe().unwrap(), Type::Int)
}

#[test]
pub fn test_ast_2() {
	let expr = Expr::BinaryOp(BinaryOp { lhs:  Box::new(Expr::Literal(Type::Int) ), rhs: (Box::new(Expr::Literal(Type::Float) )) } );

	assert!(matches!(expr.typecheck_recursive(), Result::Err(_)));
	assert!(matches!(expr.typecheck_safe(), Result::Err(_)));
}
