use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::{
    Arm, Expr, FieldPat, FieldValue, ImplItemFn, ItemFn, Pat, Stmt, Token,
    parse::Parse,
    parse_macro_input, parse_quote,
    punctuated::Punctuated,
    spanned::Spanned,
    token::{Comma, Or},
};

// A parsed function, for now a syn ItemFn or ImplItemFn
struct Parsed(ItemFn);

#[derive(Clone, Copy)]
enum CodeFlow {
    Linear, // aka normal sequential codeflow
    Async,  // Asynchronous flow, may be paused & resumed at await points
    Const,  // Code is used to evaluate a compile-time constant
}

impl CodeFlow {
    /// Infers the codeflow type based on the function signature
    fn infer(sig: &syn::Signature) -> Self {
        // Const and async (for now) are mutually exclusive
        // (There are some open RFCs that might change that)
        if sig.constness.is_some() {
            return CodeFlow::Const;
        }
        if sig.asyncness.is_some() {
            return CodeFlow::Async;
        }
        CodeFlow::Linear
    }
}

impl Parse for Parsed {
    // TODO: Make sure that const functions are not allowed
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let f: Result<ItemFn, _> = input.parse();
        if let Ok(item_fn) = f {
            return Result::Ok(Parsed(item_fn));
        };

        let f: Result<ImplItemFn, _> = input.parse();
        if let Ok(impl_fn) = f {
            return Result::Ok(Parsed(ItemFn {
                attrs: impl_fn.attrs,
                vis: impl_fn.vis,
                modifiers: impl_fn.modifiers,
                sig: impl_fn.sig,
                block: Box::new(impl_fn.block),
            }));
        };

        let error: syn::Error =
            syn::Error::new(Span::call_site(), "Macro does not work on this item");
        syn::Result::Err(error)
    }
}

impl Parsed {
    fn transform(self) -> syn::Result<proc_macro2::TokenStream> {
        let syn::ItemFn {
            attrs,
            vis,
            modifiers,
            sig,
            block,
        } = self.0;
        let flow = CodeFlow::infer(&sig);

        let block = Box::new(transform_block(*block, flow)?);

        let transformed_func = syn::ItemFn {
            attrs,
            vis,
            modifiers,
            sig,
            block,
        };

        syn::Result::Ok(quote! {#transformed_func})
    }
}

fn transform_block(mut block: syn::Block, flow: CodeFlow) -> syn::Result<syn::Block> {
    let mut transformed_stmts: Vec<syn::Stmt> = vec![];

    for stmt in block.stmts {
        transformed_stmts.push(transform_stmt(stmt, flow)?);
    }

    block.stmts = transformed_stmts;
    syn::Result::Ok(block)
}

fn transform_stmt(stmt: Stmt, flow: CodeFlow) -> syn::Result<Stmt> {
    match stmt {
        Stmt::Local(local) => syn::Result::Ok(Stmt::Local(transform_local(local, flow)?)),
        // TODO: For now pass through modules. Is there ever a case where we might need to parse the entire module?
        stmt_item @ Stmt::Item(_) => syn::Result::Ok(stmt_item),
        Stmt::Expr(expr, semi) => syn::Result::Ok(Stmt::Expr(transform_expr(expr, flow)?, semi)),
        Stmt::Macro(stmt_macro) => transform_stmt_macro(stmt_macro),
    }
}

fn transform_local(local: syn::Local, flow: CodeFlow) -> syn::Result<syn::Local> {
    let syn::Local {
        attrs,
        let_token,
        modifiers,
        pat,
        init,
        semi_token,
    } = local;

    let pat = transform_pat(pat, flow)?;
    let init: Option<syn::LocalInit> = match init {
        None => None,
        Some(syn::LocalInit {
            eq_token,
            expr,
            diverge,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);
            let diverge = match diverge {
                Some((else_tok, expr)) => Some((else_tok, Box::new(transform_expr(*expr, flow)?))),
                None => None,
            };

            Some(syn::LocalInit {
                eq_token,
                expr,
                diverge,
            })
        }
    };

    syn::Result::Ok(syn::Local {
        attrs,
        let_token,
        modifiers,
        pat,
        init,
        semi_token,
    })
}

fn transform_expr(expr: syn::Expr, flow: CodeFlow) -> syn::Result<syn::Expr> {
    let transformed_expr = match expr {
        syn::Expr::Array(syn::ExprArray {
            attrs,
            bracket_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Expr, Comma> = Punctuated::new();

            for elem in elems {
                transformed.push(transform_expr(elem, flow)?);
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
            let left = Box::new(transform_expr(*left, flow)?);
            let right = Box::new(transform_expr(*right, flow)?);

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
            let transformed_block = transform_block(block, CodeFlow::Async)?;

            syn::Expr::Async(syn::ExprAsync {
                attrs,
                async_token,
                capture,
                modifiers,
                block: transformed_block,
            })
        }
        syn::Expr::Await(syn::ExprAwait {
            attrs,
            base,
            dot_token,
            await_token,
        }) => {
            let base = Box::new(transform_expr(*base, flow)?);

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
            let left = Box::new(transform_expr(*left, flow)?);
            let right = Box::new(transform_expr(*right, flow)?);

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
            let block = transform_block(block, flow)?;

            syn::Expr::Block(syn::ExprBlock {
                attrs,
                label,
                block,
            })
        }
        syn::Expr::Break(syn::ExprBreak {
            attrs,
            break_token,
            label,
            expr,
        }) => {
            let expr = match expr {
                None => None,
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
            };

            syn::Expr::Break(syn::ExprBreak {
                attrs,
                break_token,
                label,
                expr,
            })
        }
        syn::Expr::Call(syn::ExprCall {
            attrs,
            func,
            paren_token,
            args,
        }) => {
            let mut transformed_args: Punctuated<Expr, Comma> = Punctuated::new();

            for arg in args.into_iter() {
                let transformed_arg = transform_expr(arg, flow)?;
                transformed_args.push(transformed_arg);
            }

            let transformed_func = Box::new(transform_expr(*func, flow)?);

            syn::Expr::Call(syn::ExprCall {
                attrs,
                func: transformed_func,
                paren_token,
                args: transformed_args,
            })
        }
        syn::Expr::Cast(syn::ExprCast {
            attrs,
            expr,
            as_token,
            ty,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);

            syn::Expr::Cast(syn::ExprCast {
                attrs,
                expr,
                as_token,
                ty,
            })
        }
        expr_closure @ syn::Expr::Closure(_) => {
            // TODO: Implement
            return syn::Result::Err(syn::Error::new(
                expr_closure.span(),
                "We do not support closures at the moment!",
            ));
        }
        syn::Expr::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            let block = transform_block(block, CodeFlow::Const)?;

            syn::Expr::Const(syn::PatConst {
                attrs,
                const_token,
                modifiers,
                block,
            })
        }
        continue_expr @ syn::Expr::Continue(_) => continue_expr, // No exprs within
        syn::Expr::Field(syn::ExprField {
            attrs,
            base,
            dot_token,
            member,
        }) => {
            let base = Box::new(transform_expr(*base, flow)?);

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
            let expr = Box::new(transform_expr(*expr, flow)?);
            let pat = Box::new(transform_pat(*pat, flow)?);
            let body = transform_block(body, flow)?;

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
            let expr = Box::new(transform_expr(*expr, flow)?);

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
            let cond = Box::new(transform_expr(*cond, flow)?);
            let then_branch = transform_block(then_branch, flow)?;
            let else_branch = match else_branch {
                None => None,
                Some((else_tok, expr)) => Some((else_tok, Box::new(transform_expr(*expr, flow)?))),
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
            let expr = Box::new(transform_expr(*expr, flow)?);
            let index = Box::new(transform_expr(*index, flow)?);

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
            let pat = Box::new(transform_pat(*pat, flow)?);
            let expr = Box::new(transform_expr(*expr, flow)?);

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
            let body = transform_block(body, flow)?;

            syn::Expr::Loop(syn::ExprLoop {
                attrs,
                label,
                loop_token,
                body,
            })
        }
        syn::Expr::Macro(expr_macro) => transform_expr_macro(expr_macro)?,
        syn::Expr::Match(syn::ExprMatch {
            attrs,
            match_token,
            expr,
            brace_token,
            arms,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);
            let mut transformed_arms: Vec<syn::Arm> = vec![];

            for arm in arms.into_iter() {
                let Arm {
                    attrs,
                    pat,
                    fat_arrow_token,
                    body,
                    comma,
                } = arm;

                let pat = transform_pat(pat, flow)?;
                let body = Box::new(transform_expr(*body, flow)?);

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
        syn::Expr::MethodCall(syn::ExprMethodCall {
            attrs,
            receiver,
            dot_token,
            method,
            turbofish,
            paren_token,
            args,
        }) => {
            let transformed_receiver = Box::new(transform_expr(*receiver, flow)?);

            let mut transformed_args: Punctuated<Expr, Comma> = Punctuated::new();

            for arg in args.into_iter() {
                let transformed_arg = transform_expr(arg, flow)?;
                transformed_args.push(transformed_arg);
            }

            syn::Expr::MethodCall(syn::ExprMethodCall {
                attrs,
                receiver: transformed_receiver,
                dot_token,
                method,
                turbofish,
                paren_token,
                args: transformed_args,
            })
        }
        syn::Expr::Paren(syn::ExprParen {
            attrs,
            paren_token,
            expr,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);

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
                Some(start) => Some(Box::new(transform_expr(*start, flow)?)),
            };
            let end = match end {
                None => None,
                Some(end) => Some(Box::new(transform_expr(*end, flow)?)),
            };

            syn::Expr::Range(syn::PatRange {
                attrs,
                start,
                limits,
                end,
            })
        }
        syn::Expr::RawAddr(syn::ExprRawAddr {
            attrs,
            and_token,
            raw,
            mutability,
            expr,
        }) => {
            let transformed_expr = Box::new(transform_expr(*expr, flow)?);

            syn::Expr::RawAddr(syn::ExprRawAddr {
                attrs,
                and_token,
                raw,
                mutability,
                expr: transformed_expr,
            })
        }
        syn::Expr::Reference(syn::ExprReference {
            attrs,
            and_token,
            mutability,
            expr,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);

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
            let expr = Box::new(transform_expr(*expr, flow)?);
            let len = Box::new(transform_expr(*len, flow)?);

            syn::Expr::Repeat(syn::ExprRepeat {
                attrs,
                bracket_token,
                expr,
                semi_token,
                len,
            })
        }
        syn::Expr::Return(syn::ExprReturn {
            attrs,
            return_token,
            expr,
        }) => {
            let expr = match expr {
                None => None,
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
            };

            syn::Expr::Return(syn::ExprReturn {
                attrs,
                return_token,
                expr,
            })
        }
        syn::Expr::Struct(syn::ExprStruct {
            attrs,
            qself,
            path,
            brace_token,
            fields,
            dot2_token,
            rest,
        }) => {
            let rest = match rest {
                None => None,
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
            };

            let mut transformed_fields: Punctuated<FieldValue, Token![,]> = Punctuated::new();

            for field in fields.into_iter() {
                let FieldValue {
                    attrs,
                    member,
                    colon_token,
                    expr,
                } = field;

                let expr = transform_expr(expr, flow)?;

                let field = FieldValue {
                    attrs,
                    member,
                    colon_token,
                    expr,
                };

                transformed_fields.push(field);
            }

            syn::Expr::Struct(syn::ExprStruct {
                attrs,
                qself,
                path,
                brace_token,
                fields: transformed_fields,
                dot2_token,
                rest,
            })
        }
        syn::Expr::Try(syn::ExprTry {
            attrs,
            expr,
            question_token,
        }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);

            syn::Expr::Try(syn::ExprTry {
                attrs,
                expr,
                question_token,
            })
        }
        syn::Expr::TryBlock(syn::ExprTryBlock {
            attrs,
            try_token,
            modifiers,
            block,
        }) => {
            // TODO: Does this change the flow in any way?
            let block = transform_block(block, flow)?;

            syn::Expr::TryBlock(syn::ExprTryBlock {
                attrs,
                try_token,
                modifiers,
                block,
            })
        }
        syn::Expr::Tuple(syn::ExprTuple {
            attrs,
            paren_token,
            elems,
        }) => {
            let mut transformed_elems: Punctuated<Expr, Token![,]> = Punctuated::new();

            for elem in elems.into_iter() {
                let elem = transform_expr(elem, flow)?;
                transformed_elems.push(elem);
            }

            syn::Expr::Tuple(syn::ExprTuple {
                attrs,
                paren_token,
                elems: transformed_elems,
            })
        }
        syn::Expr::Unary(syn::ExprUnary { attrs, op, expr }) => {
            let expr = Box::new(transform_expr(*expr, flow)?);

            syn::Expr::Unary(syn::ExprUnary { attrs, op, expr })
        }
        syn::Expr::Unsafe(syn::ExprUnsafe {
            attrs,
            unsafe_token,
            block,
        }) => {
            let block = transform_block(block, flow)?;

            syn::Expr::Unsafe(syn::ExprUnsafe {
                attrs,
                unsafe_token,
                block,
            })
        }
        // TODO: Verify that passing through the token stream is the right call?
        token_stream_expr @ syn::Expr::Verbatim(_) => token_stream_expr,
        syn::Expr::While(syn::ExprWhile {
            attrs,
            label,
            while_token,
            cond,
            body,
        }) => {
            let cond = Box::new(transform_expr(*cond, flow)?);
            let body = transform_block(body, flow)?;

            syn::Expr::While(syn::ExprWhile {
                attrs,
                label,
                while_token,
                cond,
                body,
            })
        }
        syn::Expr::Yield(syn::ExprYield {
            attrs,
            yield_token,
            expr,
        }) => {
            let expr = match expr {
                None => None,
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
            };

            syn::Expr::Yield(syn::ExprYield {
                attrs,
                yield_token,
                expr,
            })
        }
        unknown => {
            let err_msg = "You have encountered an unknown syntax AST node that the heap_master crate doesn't \
		        know how to transform. \
			    Rust is a constantly evolving language, so we'll sometimes see new features that aren't yet supported. \
			    Please make an issue on the heap_master Github.";
            return syn::Result::Err(syn::Error::new(unknown.span(), err_msg));
        }
    };

    syn::Result::Ok(transformed_expr)
}

fn transform_pat(pat: syn::Pat, flow: CodeFlow) -> syn::Result<syn::Pat> {
    let transformed_pat = match pat {
        syn::Pat::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            let block = transform_block(block, CodeFlow::Const)?;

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
            let pat = Box::new(transform_pat(*pat, flow)?);
            let guard = Box::new(transform_expr(*guard, flow)?);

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
                Some((at, pat)) => Some((at, Box::new(transform_pat(*pat, flow)?))),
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
        pat_macro @ syn::Pat::Macro(_) => {
            // TODO: Research this more
            return syn::Result::Err(syn::Error::new(
                pat_macro.span(),
                "We do not support macro patterns at the moment.",
            ));
        }
        syn::Pat::Or(syn::PatOr {
            attrs,
            leading_vert,
            cases,
        }) => {
            let mut transformed: Punctuated<syn::Pat, Or> = Punctuated::new();
            for case in cases.into_iter() {
                let case = transform_pat(case, flow)?;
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
            let pat = Box::new(transform_pat(*pat, flow)?);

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
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
                None => None,
            };
            let end = match end {
                Some(expr) => Some(Box::new(transform_expr(*expr, flow)?)),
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
            let pat = Box::new(transform_pat(*pat, flow)?);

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
                let pat = transform_pat(pat, flow)?;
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
                    pat: Box::new(transform_pat(*pat, flow)?),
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
                let elem = transform_pat(elem, flow)?;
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
                let elem = transform_pat(elem, flow)?;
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
            let pat = Box::new(transform_pat(*pat, flow)?);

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
    };

    syn::Result::Ok(transformed_pat)
}

#[proc_macro_attribute]
pub fn heapify(_attr: proc_macro::TokenStream, item: proc_macro::TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as Parsed);

    let output = input.transform();

    let output_tokenstream: TokenStream =
        output.unwrap_or_else(syn::Error::into_compile_error).into();

    output_tokenstream
}

/// Transforms a stmt_macro into the appropriate call
fn transform_stmt_macro(stmt_macro: syn::StmtMacro) -> syn::Result<syn::Stmt> {
    let transformed_stmt_macro = if is_heap_call_macro(&stmt_macro.mac) {
        let stmt: Stmt = parse_quote! {println!("heap_call()")};
        stmt
    } else {
        syn::Stmt::Macro(stmt_macro)
    };

    syn::Result::Ok(transformed_stmt_macro)
}

fn transform_expr_macro(expr_macro: syn::ExprMacro) -> syn::Result<syn::Expr> {
    let transformed_expr_macro = if is_heap_call_macro(&expr_macro.mac) {
        let expr: syn::Expr = syn::parse2(expr_macro.mac.tokens).unwrap();
        expr
    } else {
        syn::Expr::Macro(expr_macro)
    };

    syn::Result::Ok(transformed_expr_macro)
}

/// Given a [``Macro``] object, determines whether the macro is a "heap_call" invocation
fn is_heap_call_macro(mac: &syn::Macro) -> bool {
    let syn::Macro { path, .. } = mac;
    let last = path.segments.last();

    let Some(seg) = last else { return false };

    if seg.ident == "heap_call" {
        return true;
    }

    false
}
