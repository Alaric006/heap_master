use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::{
    Arm, Block, Expr, FieldPat, ImplItemFn, ItemFn, Pat, Stmt, Token,
    parse::Parse,
    parse_macro_input,
    punctuated::Punctuated,
    token::{Comma, Or},
};

// A parsed function, for now a syn ItemFn or ImplItemFn
struct Parsed(ItemFn);

impl Parse for Parsed {
    // TODO: Make sure that const functions are not allowed
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let f: Result<ItemFn, _> = input.parse();
        if let Ok(itemFn) = f {
            return Result::Ok(Parsed(itemFn));
        };

        let f: Result<ImplItemFn, _> = input.parse();
        if let Ok(implFn) = f {
            return Result::Ok(Parsed(ItemFn {
                attrs: implFn.attrs,
                vis: implFn.vis,
                modifiers: implFn.modifiers,
                sig: implFn.sig,
                block: Box::new(implFn.block),
            }));
        };

        let error: syn::Error =
            syn::Error::new(Span::call_site(), "Macro does not work on this item");
        return syn::Result::Err(error);
    }
}

fn generated(mut parsed: Parsed) -> Box<syn::Block> {
    let mut block = parsed.0.block;

    block.stmts = block
        .stmts
        .iter()
        .map(|stmt| match stmt {
            Stmt::Local(_) => {
                todo!()
            }
            Stmt::Expr(exp, opt) => {
                todo!()
            }
            Stmt::Item(item) => {
                todo!()
            }
            Stmt::Macro(_) => {
                todo!();
            }
        })
        .collect();

    block
}

fn transform_block(mut block: syn::Block) -> syn::Block {
    let mut transformed_stmts: Vec<syn::Stmt> = vec![];

    for stmt in block.stmts {
        transformed_stmts.push(transform_stmt(stmt));
    }

    block.stmts = transformed_stmts;
    block
}

fn transform_stmt(mut stmt: Stmt) -> Stmt {
    match stmt {
        Stmt::Local(local) => todo!(),
        Stmt::Item(item) => todo!(),
        Stmt::Expr(expr, semi) => {
            let expr = transform_expr(expr);
            Stmt::Expr(expr, semi)
        }
        stmt_macro @ Stmt::Macro(_) => stmt_macro, // Pass macros through, should not be used
    }
}

fn transform_expr(expr: syn::Expr) -> syn::Expr {
    match expr {
        syn::Expr::Array(syn::ExprArray {
            attrs,
            bracket_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Expr, Comma> = Punctuated::new();

            for elem in elems {
                transformed.push(transform_expr(elem));
            }

            syn::Expr::Array(syn::ExprArray {
                attrs,
                bracket_token,
                elems: transformed,
            })
        }
        syn::Expr::Assign(syn::ExprAssign {
            attrs,
            left,
            eq_token,
            right,
        }) => {
            let left = Box::new(transform_expr(*left));
            let right = Box::new(transform_expr(*right));

            syn::Expr::Assign(syn::ExprAssign {
                attrs,
                left,
                eq_token,
                right,
            })
        }
        syn::Expr::Async(syn::ExprAsync {
            attrs,
            async_token,
            capture,
            modifiers,
            block,
        }) => {
            let transformed_block = transform_block(block);

            syn::Expr::Async(syn::ExprAsync {
                attrs,
                async_token,
                capture,
                modifiers,
                block: transformed_block,
            })
        }
        // TODO: Think how to deal with await
        syn::Expr::Await(syn::ExprAwait {
            attrs,
            base,
            dot_token,
            await_token,
        }) => {
            let base = Box::new(transform_expr(*base));

            syn::Expr::Await(syn::ExprAwait {
                attrs,
                base,
                dot_token,
                await_token,
            })
        }
        syn::Expr::Binary(syn::ExprBinary {
            attrs,
            left,
            op,
            right,
        }) => {
            let left = Box::new(transform_expr(*left));
            let right = Box::new(transform_expr(*right));

            syn::Expr::Binary(syn::ExprBinary {
                attrs,
                left,
                op,
                right,
            })
        }
        syn::Expr::Block(syn::ExprBlock {
            attrs,
            label,
            block,
        }) => {
            let block = transform_block(block);

            syn::Expr::Block(syn::ExprBlock {
                attrs,
                label,
                block,
            })
        }
        // TODO: Technically someone could call break with an expr, how the hell do I deal with this?
        syn::Expr::Break(syn::ExprBreak {
            attrs,
            break_token,
            label,
            expr: expr_1,
        }) => todo!(),
        // TODO: This is the big bad
        syn::Expr::Call(syn::ExprCall {
            attrs,
            func,
            paren_token,
            args,
        }) => todo!(),
        syn::Expr::Cast(syn::ExprCast {
            attrs,
            expr,
            as_token,
            ty,
        }) => {
            let expr = Box::new(transform_expr(*expr));

            syn::Expr::Cast(syn::ExprCast {
                attrs,
                expr,
                as_token,
                ty,
            })
        }
        // TODO: wtf?
        syn::Expr::Closure(syn::ExprClosure {
            attrs,
            lifetimes,
            modifiers,
            constness,
            asyncness,
            capture,
            inputs_begin,
            inputs,
            inputs_end,
            output,
            body,
        }) => todo!(),
        syn::Expr::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            todo!()
        }
        continue_expr @ syn::Expr::Continue(_) => continue_expr, // No exprs within
        syn::Expr::Field(syn::ExprField {
            attrs,
            base,
            dot_token,
            member,
        }) => {
            let base = Box::new(transform_expr(*base));

            syn::Expr::Field(syn::ExprField {
                attrs,
                base,
                dot_token,
                member,
            })
        }
        syn::Expr::ForLoop(syn::ExprForLoop {
            attrs,
            label,
            for_token,
            pat,
            in_token,
            expr,
            body,
        }) => {
            let expr = Box::new(transform_expr(*expr));
            let pat = Box::new(transform_pat(*pat));
            let body = transform_block(body);

            syn::Expr::ForLoop(syn::ExprForLoop {
                attrs,
                label,
                for_token,
                pat,
                in_token,
                expr,
                body,
            })
        }
        syn::Expr::Group(syn::ExprGroup {
            attrs,
            group_token,
            expr,
        }) => {
            let expr = Box::new(transform_expr(*expr));

            syn::Expr::Group(syn::ExprGroup {
                attrs,
                group_token,
                expr,
            })
        }
        syn::Expr::If(syn::ExprIf {
            attrs,
            if_token,
            cond,
            then_branch,
            else_branch,
        }) => {
            let cond = Box::new(transform_expr(*cond));
            let then_branch = transform_block(then_branch);
            let else_branch = match else_branch {
                None => None,
                Some((else_tok, expr)) => Some((else_tok, Box::new(transform_expr(*expr)))),
            };

            syn::Expr::If(syn::ExprIf {
                attrs,
                if_token,
                cond,
                then_branch,
                else_branch,
            })
        }
        syn::Expr::Index(syn::ExprIndex {
            attrs,
            expr,
            bracket_token,
            index,
        }) => {
            let expr = Box::new(transform_expr(*expr));
            let index = Box::new(transform_expr(*index));

            syn::Expr::Index(syn::ExprIndex {
                attrs,
                expr,
                bracket_token,
                index,
            })
        }
        expr_infer @ syn::Expr::Infer(_) => expr_infer,
        syn::Expr::Let(syn::ExprLet {
            attrs,
            let_token,
            pat,
            eq_token,
            expr,
        }) => {
            let pat = Box::new(transform_pat(*pat));
            let expr = Box::new(transform_expr(*expr));

            syn::Expr::Let(syn::ExprLet {
                attrs,
                let_token,
                pat,
                eq_token,
                expr,
            })
        }
        expr_lit @ syn::Expr::Lit(_) => expr_lit,
        syn::Expr::Loop(syn::ExprLoop {
            attrs,
            label,
            loop_token,
            body,
        }) => {
            let body = transform_block(body);

            syn::Expr::Loop(syn::ExprLoop {
                attrs,
                label,
                loop_token,
                body,
            })
        }
        syn::Expr::Macro(expr_macro) => todo!(),
        syn::Expr::Match(syn::ExprMatch {
            attrs,
            match_token,
            expr,
            brace_token,
            arms,
        }) => {
            let expr = Box::new(transform_expr(*expr));
            let mut transformed_arms: Vec<syn::Arm> = vec![];

            for arm in arms.into_iter() {
                let Arm {
                    attrs,
                    pat,
                    fat_arrow_token,
                    body,
                    comma,
                } = arm;

                let pat = transform_pat(pat);
                let body = Box::new(transform_expr(*body));

                let arm = Arm {
                    attrs,
                    pat,
                    fat_arrow_token,
                    body,
                    comma,
                };

                transformed_arms.push(arm);
            }

            syn::Expr::Match(syn::ExprMatch {
                attrs,
                match_token,
                expr,
                brace_token,
                arms: transformed_arms,
            })
        }
        // TODO: This one is also bad
        syn::Expr::MethodCall(expr_method_call) => todo!(),
        syn::Expr::Paren(syn::ExprParen {
            attrs,
            paren_token,
            expr,
        }) => {
            let expr = Box::new(transform_expr(*expr));

            syn::Expr::Paren(syn::ExprParen {
                attrs,
                paren_token,
                expr,
            })
        }
        expr_path @ syn::Expr::Path(_) => expr_path,
        syn::Expr::Range(syn::PatRange {
            attrs,
            start,
            limits,
            end,
        }) => {
            let start = match start {
                None => None,
                Some(start) => Some(Box::new(transform_expr(*start))),
            };
            let end = match end {
                None => None,
                Some(end) => Some(Box::new(transform_expr(*end))),
            };

            syn::Expr::Range(syn::PatRange {
                attrs,
                start,
                limits,
                end,
            })
        }
        // TODO: Warn for using this is ExprRawAddr?
        syn::Expr::RawAddr(syn::ExprRawAddr {
            attrs,
            and_token,
            raw,
            mutability,
            expr,
        }) => todo!(),
        syn::Expr::Reference(syn::ExprReference {
            attrs,
            and_token,
            mutability,
            expr,
        }) => {
            let expr = Box::new(transform_expr(*expr));

            syn::Expr::Reference(syn::ExprReference {
                attrs,
                and_token,
                mutability,
                expr,
            })
        }
        syn::Expr::Repeat(syn::ExprRepeat {
            attrs,
            bracket_token,
            expr,
            semi_token,
            len,
        }) => {
            let expr = Box::new(transform_expr(*expr));
            let len = Box::new(transform_expr(*len));

            syn::Expr::Repeat(syn::ExprRepeat {
                attrs,
                bracket_token,
                expr,
                semi_token,
                len,
            })
        }
        syn::Expr::Return(expr_return) => todo!(),
        syn::Expr::Struct(expr_struct) => todo!(),
        syn::Expr::Try(expr_try) => todo!(),
        syn::Expr::TryBlock(expr_try_block) => todo!(),
        syn::Expr::Tuple(expr_tuple) => todo!(),
        syn::Expr::Unary(expr_unary) => todo!(),
        syn::Expr::Unsafe(expr_unsafe) => todo!(),
        syn::Expr::Verbatim(token_stream) => todo!(),
        syn::Expr::While(expr_while) => todo!(),
        syn::Expr::Yield(expr_yield) => todo!(),
        _ => todo!(),
    }
}

fn transform_pat(pat: syn::Pat) -> syn::Pat {
    match pat {
        syn::Pat::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            let block = transform_block(block);

            syn::Pat::Const(syn::PatConst {
                attrs,
                const_token,
                modifiers,
                block,
            })
        }
        syn::Pat::Guard(syn::PatGuard {
            attrs,
            pat,
            if_token,
            guard,
        }) => {
            let pat = Box::new(transform_pat(*pat));
            let guard = Box::new(transform_expr(*guard));

            syn::Pat::Guard(syn::PatGuard {
                attrs,
                pat,
                if_token,
                guard,
            })
        }
        syn::Pat::Ident(syn::PatIdent {
            attrs,
            by_ref,
            mutability,
            ident,
            subpat,
        }) => {
            let subpat = match subpat {
                None => None,
                Some((at, pat)) => Some((at, Box::new(transform_pat(*pat)))),
            };
            syn::Pat::Ident(syn::PatIdent {
                attrs,
                by_ref,
                mutability,
                ident,
                subpat,
            })
        }
        pat_lit @ syn::Pat::Lit(_) => pat_lit,
        syn::Pat::Macro(syn::PatMacro { attrs, mac }) => {
            todo!()
        }
        syn::Pat::Or(syn::PatOr {
            attrs,
            leading_vert,
            cases,
        }) => {
            let mut transformed: Punctuated<syn::Pat, Or> = Punctuated::new();
            for case in cases.into_iter() {
                let case = transform_pat(case);
                transformed.push(case);
            }

            syn::Pat::Or(syn::PatOr {
                attrs,
                leading_vert,
                cases: transformed,
            })
        }
        syn::Pat::Paren(syn::PatParen {
            attrs,
            paren_token,
            pat,
        }) => {
            let pat = Box::new(transform_pat(*pat));

            syn::Pat::Paren(syn::PatParen {
                attrs,
                paren_token,
                pat,
            })
        }
        pat_path @ syn::Pat::Path(_) => pat_path,
        syn::Pat::Range(syn::PatRange {
            attrs,
            start,
            limits,
            end,
        }) => {
            let start = match start {
                Some(expr) => Some(Box::new(transform_expr(*expr))),
                None => None,
            };
            let end = match end {
                Some(expr) => Some(Box::new(transform_expr(*expr))),
                None => None,
            };

            syn::Pat::Range(syn::PatRange {
                attrs,
                start,
                limits,
                end,
            })
        }
        syn::Pat::Reference(syn::PatReference {
            attrs,
            and_token,
            mutability,
            pat,
        }) => {
            let pat = Box::new(transform_pat(*pat));

            syn::Pat::Reference(syn::PatReference {
                attrs,
                and_token,
                mutability,
                pat,
            })
        }
        pat_rest @ syn::Pat::Rest(_) => pat_rest,
        syn::Pat::Slice(syn::PatSlice {
            attrs,
            bracket_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Pat, Token![,]> = Punctuated::new();

            for pat in elems.into_iter() {
                let pat = transform_pat(pat);
                transformed.push(pat);
            }

            syn::Pat::Slice(syn::PatSlice {
                attrs,
                bracket_token,
                elems: transformed,
            })
        }
        syn::Pat::Struct(syn::PatStruct {
            attrs,
            qself,
            path,
            brace_token,
            fields,
            rest,
        }) => {
            let mut transformed: Punctuated<FieldPat, Token![,]> = Punctuated::new();
            for FieldPat {
                attrs,
                member,
                colon_token,
                pat,
            } in fields.into_iter()
            {
                let field = FieldPat {
                    attrs,
                    member,
                    colon_token,
                    pat: Box::new(transform_pat(*pat)),
                };
                transformed.push(field);
            }

            syn::Pat::Struct(syn::PatStruct {
                attrs,
                qself,
                path,
                brace_token,
                fields: transformed,
                rest,
            })
        }
        syn::Pat::Tuple(syn::PatTuple {
            attrs,
            paren_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Pat, Token![,]> = Punctuated::new();

            for elem in elems.into_iter() {
                let elem = transform_pat(elem);
                transformed.push(elem);
            }

            syn::Pat::Tuple(syn::PatTuple {
                attrs,
                paren_token,
                elems: transformed,
            })
        }
        syn::Pat::TupleStruct(syn::PatTupleStruct {
            attrs,
            qself,
            path,
            paren_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Pat, Token![,]> = Punctuated::new();

            for elem in elems.into_iter() {
                let elem = transform_pat(elem);
                transformed.push(elem);
            }

            syn::Pat::TupleStruct(syn::PatTupleStruct {
                attrs,
                qself,
                path,
                paren_token,
                elems: transformed,
            })
        }
        syn::Pat::Type(syn::PatType {
            attrs,
            pat,
            colon_token,
            ty,
        }) => {
            let pat = Box::new(transform_pat(*pat));

            syn::Pat::Type(syn::PatType {
                attrs,
                pat,
                colon_token,
                ty,
            })
        }
        pat_verbatim @ syn::Pat::Verbatim(_) => pat_verbatim,
        pat_wild @ syn::Pat::Wild(_) => pat_wild,
        wild => wild,
    }
}

/**
 * Potential Issues to scan:
 * Support for calls inside a macro?
**/

#[proc_macro_attribute]
pub fn heapify(_attr: proc_macro::TokenStream, item: proc_macro::TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as Parsed);

    TokenStream::from(quote!(input))
}
