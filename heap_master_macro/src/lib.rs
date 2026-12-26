mod lifetime;
use lifetime::qualify_elided_lifetimes;
use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{quote, quote_spanned};
use syn::{
    Arm, Expr, FieldPat, FieldValue, ImplItemFn, ItemFn, Pat, Stmt, Token, TraitItemFn,
    parse::Parse,
    parse_macro_input, parse_quote,
    punctuated::Punctuated,
    spanned::Spanned,
    token::{Comma, Or},
};

// A parsed function, for now a syn ItemFn or ImplItemFn
struct ParsedFn {
    func: syn::ItemFn,
    is_impl_item_fn: bool,
}

struct ParsedFnDef(syn::TraitItemFn);

enum Parsed {
    Fn(ParsedFn),
    FnDef(ParsedFnDef),
}

/// Keeps track of encapsulating environment that are invalid to specify a heap_call within
#[derive(Copy, Clone)]
enum ProblemCodeEnv {
    Closure, // Code is encapsulated in a closure
    Const,   // Code is used to evaluate a compile-time constant
}

#[derive(Copy, Clone)]
struct HeapMasterCodeEnv(Option<ProblemCodeEnv>);

impl HeapMasterCodeEnv {
    fn infer(sig: &syn::Signature) -> Self {
        if sig.constness.is_some() {
            return Self(Option::Some(ProblemCodeEnv::Const));
        }

        Self(Option::None)
    }

    fn problem_env(prob_env: ProblemCodeEnv) -> Self {
        Self(Option::Some(prob_env))
    }

    #[allow(dead_code)]
    fn clean_env() -> Self {
        Self(Option::None)
    }

    fn get_env(self) -> Option<ProblemCodeEnv> {
        self.0
    }
}

impl Parse for Parsed {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let f_def: Result<TraitItemFn, _> = input.parse();
        if let Ok(trait_def) = f_def {
            return Result::Ok(Parsed::FnDef(ParsedFnDef(trait_def)));
        }
        let f: Result<ItemFn, _> = input.parse();
        if let Ok(item_fn) = f {
            return Result::Ok(Parsed::Fn(ParsedFn {
                func: item_fn,
                is_impl_item_fn: false,
            }));
        };

        let f: Result<ImplItemFn, _> = input.parse();
        if let Ok(impl_fn) = f {
            return Result::Ok(Parsed::Fn(ParsedFn {
                func: ItemFn {
                    attrs: impl_fn.attrs,
                    vis: impl_fn.vis,
                    modifiers: impl_fn.modifiers,
                    sig: impl_fn.sig,
                    block: Box::new(impl_fn.block),
                },
                is_impl_item_fn: true,
            }));
        };
        let error: syn::Error = syn::Error::new(input.span(), "Macro does not work on this item");
        syn::Result::Err(error)
    }
}

fn forward_params(
    sig: &syn::Signature,
) -> (
    Punctuated<syn::FnArg, Token![,]>,
    Vec<proc_macro2::TokenStream>,
) {
    let mut wrapper_inputs: Punctuated<syn::FnArg, Token![,]> = Punctuated::new();
    let mut forwarded: Vec<proc_macro2::TokenStream> = vec![];

    for (i, arg) in sig.inputs.iter().enumerate() {
        match arg {
            syn::FnArg::Receiver(receiver) => {
                wrapper_inputs.push(syn::FnArg::Receiver(receiver.clone()));
                forwarded.push(quote! { self });
            }
            syn::FnArg::Typed(pat_type) => {
                let ident = match &*pat_type.pat {
                    Pat::Ident(p) if p.by_ref.is_none() && p.subpat.is_none() => p.ident.clone(),
                    _ => syn::Ident::new(&format!("__heap_arg_{}", i), Span::call_site()),
                };
                let mut pat_type = pat_type.clone();
                pat_type.pat = parse_quote!(#ident);
                wrapper_inputs.push(syn::FnArg::Typed(pat_type));
                forwarded.push(quote! { #ident });
            }
        }
    }

    (wrapper_inputs, forwarded)
}

fn generate_async_heap_fn_ident(base_iden: &syn::Ident) -> syn::Ident {
    let base_iden_str: String = base_iden.to_string();
    let async_heap_fn_iden: String = format!("{}_async_heap", base_iden_str);
    syn::Ident::new(&async_heap_fn_iden, base_iden.span())
}

const SPAWNER_IDENT: &str = "__heap_spawner";
const SPAWNER_LIFETIME: &str = "'__heap";

fn validate_fn_sig(sig: &syn::Signature) -> syn::Result<()> {
    let constness = sig.constness;
    if let Some(constness) = constness {
        return syn::Result::Err(syn::Error::new(
            constness.span(),
            "heapify cannot be applied to a `const fn`: futures cannot be polled in a const context.",
        ));
    }
    let asyncness = sig.asyncness;
    if let Some(asyncness) = asyncness {
        return syn::Result::Err(syn::Error::new(
            asyncness.span(),
            "heapify does not yet support transforming async functions. This is a feature we are looking to add in the future.
             Please let us know if this is something important to you so we can prioritize its implementation!",
        ));
    }

    syn::Result::Ok(())
}

fn generate_wrapper_sig(sig: &syn::Signature) -> syn::Signature {
    let mut wrapper_sig = sig.clone();
    let (wrapper_args, _) = forward_params(sig);
    wrapper_sig.inputs = wrapper_args;
    wrapper_sig
}

fn generate_wrapper_body(sig: &syn::Signature, is_impl_item_fn: bool) -> syn::Block {
    let spawner_ident = syn::Ident::new(SPAWNER_IDENT, Span::call_site());
    let async_heap_fn_iden = generate_async_heap_fn_ident(&sig.ident);
    let (_, forwarded) = forward_params(sig);
    let call = if sig.receiver().is_some() || is_impl_item_fn {
        quote! { Self::#async_heap_fn_iden(
            #(#forwarded,)* #spawner_ident)
        }
    } else {
        quote!(#async_heap_fn_iden(#(#forwarded,)* #spawner_ident))
    };

    let block: syn::Block = parse_quote! {
        {
            let mut __heap_executor = ::heap_master::Executor::new();
            let #spawner_ident = __heap_executor.spawner();
            __heap_executor.execute(#call)
        }
    };

    block
}

fn generate_async_heap_fn_sig(sig: &syn::Signature) -> syn::Signature {
    let mut new_sig = sig.clone();
    new_sig.ident = generate_async_heap_fn_ident(&sig.ident);
    new_sig.asyncness = Some(Token![async](Span::call_site()));
    new_sig.abi = None;
    let spawner_ident = syn::Ident::new(SPAWNER_IDENT, Span::call_site());

    // Adding __heap_spawner as a parameter can mess up lifetime elision inference
    qualify_elided_lifetimes(&mut new_sig);

    let spawner_lifetime = syn::Lifetime::new(SPAWNER_LIFETIME, Span::call_site());
    new_sig
        .generics
        .params
        .insert(0, parse_quote! { #spawner_lifetime });
    new_sig
        .inputs
        .push(parse_quote! { #spawner_ident: ::heap_master::Spawner<#spawner_lifetime> });

    new_sig
}

impl ParsedFn {
    /// Emits the transformed async function and the synchronous wrapper that drives it.
    fn transform(self) -> syn::Result<proc_macro2::TokenStream> {
        validate_fn_sig(&self.func.sig)?;
        let wrapper = self.sync_wrapper();
        let async_fn = self.async_heap_fn()?;

        syn::Result::Ok(quote! {
            #async_fn
            #wrapper
        })
    }

    fn async_heap_fn(&self) -> syn::Result<proc_macro2::TokenStream> {
        let mut transformed_func = self.func.clone();
        transformed_func.sig = generate_async_heap_fn_sig(&self.func.sig);

        let code_env = HeapMasterCodeEnv::infer(&transformed_func.sig);
        *transformed_func.block = transform_block(*transformed_func.block, code_env)?;

        syn::Result::Ok(quote! {
            #[doc(hidden)]
            #transformed_func
        })
    }

    fn sync_wrapper(&self) -> proc_macro2::TokenStream {
        let mut wrapper_func = self.func.clone();
        wrapper_func.sig = generate_wrapper_sig(&self.func.sig);
        *wrapper_func.block = generate_wrapper_body(&self.func.sig, self.is_impl_item_fn);
        quote! { #wrapper_func }
    }
}

impl ParsedFnDef {
    fn transform(&self) -> syn::Result<proc_macro2::TokenStream> {
        validate_fn_sig(&self.0.sig)?;

        let wrapper = self.sync_wrapper();
        let async_fn = self.async_heap_fn()?;

        syn::Result::Ok(quote! {
            #async_fn
            #wrapper
        })
    }

    fn async_heap_fn(&self) -> syn::Result<proc_macro2::TokenStream> {
        let mut transformed_func = self.0.clone();
        transformed_func.sig = generate_async_heap_fn_sig(&self.0.sig);

        let code_env = HeapMasterCodeEnv::infer(&transformed_func.sig);
        if let Some(block) = transformed_func.default {
            transformed_func.default = Some(transform_block(block, code_env)?);
        };

        syn::Result::Ok(quote! {
            #[doc(hidden)]
            #[allow(async_fn_in_trait)]
            #transformed_func
        })
    }

    fn sync_wrapper(&self) -> proc_macro2::TokenStream {
        let mut wrapper_func = self.0.clone();
        wrapper_func.sig = generate_wrapper_sig(&self.0.sig);
        if wrapper_func.default.is_some() {
            // TODO: Some way to check for is_impl_item_fn?
            wrapper_func.default = Some(generate_wrapper_body(&self.0.sig, false));
        };

        quote! { #wrapper_func }
    }
}

impl Parsed {
    fn transform(self) -> syn::Result<proc_macro2::TokenStream> {
        match self {
            Parsed::Fn(func) => func.transform(),
            Parsed::FnDef(func_def) => func_def.transform(),
        }
    }
}

/// Makes a recursive function stack safe by rewriting its `heap_call!()` invocations.
/// If you receive lifetime errors, explicitly annotate infered lifetimes for each parameter, i.e `Foo<'_>` instead of `Foo`
#[proc_macro_attribute]
pub fn heapify(_attr: proc_macro::TokenStream, item: proc_macro::TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as Parsed);

    let output = input.transform();

    let output_tokenstream: TokenStream =
        output.unwrap_or_else(syn::Error::into_compile_error).into();

    output_tokenstream
}

fn transform_block(mut block: syn::Block, code_env: HeapMasterCodeEnv) -> syn::Result<syn::Block> {
    let mut transformed_stmts: Vec<syn::Stmt> = vec![];

    for stmt in block.stmts {
        transformed_stmts.push(transform_stmt(stmt, code_env)?);
    }

    block.stmts = transformed_stmts;
    syn::Result::Ok(block)
}

fn transform_stmt(stmt: Stmt, code_env: HeapMasterCodeEnv) -> syn::Result<Stmt> {
    match stmt {
        Stmt::Local(local) => syn::Result::Ok(Stmt::Local(transform_local(local, code_env)?)),
        stmt_item @ Stmt::Item(_) => syn::Result::Ok(stmt_item), // Nothing inside item to recurse
        Stmt::Expr(expr, semi) => {
            syn::Result::Ok(Stmt::Expr(transform_expr(expr, code_env)?, semi))
        }
        Stmt::Macro(stmt_macro) => transform_stmt_macro(stmt_macro, code_env),
    }
}

fn transform_local(local: syn::Local, code_env: HeapMasterCodeEnv) -> syn::Result<syn::Local> {
    let syn::Local {
        attrs,
        let_token,
        modifiers,
        pat,
        init,
        semi_token,
    } = local;

    let pat = transform_pat(pat, code_env)?;
    let init: Option<syn::LocalInit> = match init {
        None => None,
        Some(syn::LocalInit {
            eq_token,
            expr,
            diverge,
        }) => {
            let expr = Box::new(transform_expr(*expr, code_env)?);
            let diverge = match diverge {
                Some((else_tok, expr)) => {
                    Some((else_tok, Box::new(transform_expr(*expr, code_env)?)))
                }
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

fn transform_expr(expr: syn::Expr, code_env: HeapMasterCodeEnv) -> syn::Result<syn::Expr> {
    let transformed_expr = match expr {
        syn::Expr::Array(syn::ExprArray {
            attrs,
            bracket_token,
            elems,
        }) => {
            let mut transformed: Punctuated<Expr, Comma> = Punctuated::new();

            for elem in elems {
                transformed.push(transform_expr(elem, code_env)?);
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
            let left = Box::new(transform_expr(*left, code_env)?);
            let right = Box::new(transform_expr(*right, code_env)?);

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
            let transformed_block = transform_block(block, code_env)?;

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
            let base = Box::new(transform_expr(*base, code_env)?);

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
            let left = Box::new(transform_expr(*left, code_env)?);
            let right = Box::new(transform_expr(*right, code_env)?);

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
            let block = transform_block(block, code_env)?;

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
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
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
                let transformed_arg = transform_expr(arg, code_env)?;
                transformed_args.push(transformed_arg);
            }

            let transformed_func = Box::new(transform_expr(*func, code_env)?);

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
            let expr = Box::new(transform_expr(*expr, code_env)?);

            syn::Expr::Cast(syn::ExprCast {
                attrs,
                expr,
                as_token,
                ty,
            })
        }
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
        }) => {
            let mut transformed_inputs: Punctuated<syn::Pat, Token![,]> = Punctuated::new();

            for input in inputs.into_iter() {
                let transformed_input = transform_pat(
                    input,
                    HeapMasterCodeEnv::problem_env(ProblemCodeEnv::Closure),
                )?;
                transformed_inputs.push(transformed_input);
            }

            let transformed_body: Box<Expr> = Box::new(transform_expr(
                *body,
                HeapMasterCodeEnv::problem_env(ProblemCodeEnv::Closure),
            )?);

            syn::Expr::Closure(syn::ExprClosure {
                attrs,
                lifetimes,
                modifiers,
                constness,
                asyncness,
                capture,
                inputs_begin,
                inputs: transformed_inputs,
                inputs_end,
                output,
                body: transformed_body,
            })
        }
        syn::Expr::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            let block =
                transform_block(block, HeapMasterCodeEnv::problem_env(ProblemCodeEnv::Const))?;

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
            let base = Box::new(transform_expr(*base, code_env)?);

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
            let expr = Box::new(transform_expr(*expr, code_env)?);
            let pat = Box::new(transform_pat(*pat, code_env)?);
            let body = transform_block(body, code_env)?;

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
            let expr = Box::new(transform_expr(*expr, code_env)?);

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
            let cond = Box::new(transform_expr(*cond, code_env)?);
            let then_branch = transform_block(then_branch, code_env)?;
            let else_branch = match else_branch {
                None => None,
                Some((else_tok, expr)) => {
                    Some((else_tok, Box::new(transform_expr(*expr, code_env)?)))
                }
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
            let expr = Box::new(transform_expr(*expr, code_env)?);
            let index = Box::new(transform_expr(*index, code_env)?);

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
            let pat = Box::new(transform_pat(*pat, code_env)?);
            let expr = Box::new(transform_expr(*expr, code_env)?);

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
            let body = transform_block(body, code_env)?;

            syn::Expr::Loop(syn::ExprLoop {
                attrs,
                label,
                loop_token,
                body,
            })
        }
        syn::Expr::Macro(expr_macro) => transform_expr_macro(expr_macro, code_env)?,
        syn::Expr::Match(syn::ExprMatch {
            attrs,
            match_token,
            expr,
            brace_token,
            arms,
        }) => {
            let expr = Box::new(transform_expr(*expr, code_env)?);
            let mut transformed_arms: Vec<syn::Arm> = vec![];

            for arm in arms.into_iter() {
                let Arm {
                    attrs,
                    pat,
                    fat_arrow_token,
                    body,
                    comma,
                } = arm;

                let pat = transform_pat(pat, code_env)?;
                let body = Box::new(transform_expr(*body, code_env)?);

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
            let transformed_receiver = Box::new(transform_expr(*receiver, code_env)?);

            let mut transformed_args: Punctuated<Expr, Comma> = Punctuated::new();

            for arg in args.into_iter() {
                let transformed_arg = transform_expr(arg, code_env)?;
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
            let expr = Box::new(transform_expr(*expr, code_env)?);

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
                Some(start) => Some(Box::new(transform_expr(*start, code_env)?)),
            };
            let end = match end {
                None => None,
                Some(end) => Some(Box::new(transform_expr(*end, code_env)?)),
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
            let transformed_expr = Box::new(transform_expr(*expr, code_env)?);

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
            let expr = Box::new(transform_expr(*expr, code_env)?);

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
            let expr = Box::new(transform_expr(*expr, code_env)?);
            let len = Box::new(transform_expr(*len, code_env)?);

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
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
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
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
            };

            let mut transformed_fields: Punctuated<FieldValue, Token![,]> = Punctuated::new();

            for field in fields.into_iter() {
                let FieldValue {
                    attrs,
                    member,
                    colon_token,
                    expr,
                } = field;

                let expr = transform_expr(expr, code_env)?;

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
            let expr = Box::new(transform_expr(*expr, code_env)?);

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
            let block = transform_block(block, code_env)?;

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
                let elem = transform_expr(elem, code_env)?;
                transformed_elems.push(elem);
            }

            syn::Expr::Tuple(syn::ExprTuple {
                attrs,
                paren_token,
                elems: transformed_elems,
            })
        }
        syn::Expr::Unary(syn::ExprUnary { attrs, op, expr }) => {
            let expr = Box::new(transform_expr(*expr, code_env)?);

            syn::Expr::Unary(syn::ExprUnary { attrs, op, expr })
        }
        syn::Expr::Unsafe(syn::ExprUnsafe {
            attrs,
            unsafe_token,
            block,
        }) => {
            let block = transform_block(block, code_env)?;

            syn::Expr::Unsafe(syn::ExprUnsafe {
                attrs,
                unsafe_token,
                block,
            })
        }
        syn::Expr::Verbatim(tokens) => {
            let span = tokens.span();
            let warning = quote_spanned! { span =>
                {
                    #[deprecated(
                        note="heap_master could not parse this block, \
                        any heap_call!() invocations within this block will be left unexpanded."
                    )]
                    #[allow(dead_code)]
                    const HEAP_MASTER_UNPARSED: () = ();
                    let _ = HEAP_MASTER_UNPARSED;
                    #tokens
                }
            };
            let warned_expr: syn::Expr = syn::parse2(warning)?;
            warned_expr
        }
        syn::Expr::While(syn::ExprWhile {
            attrs,
            label,
            while_token,
            cond,
            body,
        }) => {
            let cond = Box::new(transform_expr(*cond, code_env)?);
            let body = transform_block(body, code_env)?;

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
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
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

fn transform_pat(pat: syn::Pat, code_env: HeapMasterCodeEnv) -> syn::Result<syn::Pat> {
    let transformed_pat = match pat {
        syn::Pat::Const(syn::PatConst {
            attrs,
            const_token,
            modifiers,
            block,
        }) => {
            let block =
                transform_block(block, HeapMasterCodeEnv::problem_env(ProblemCodeEnv::Const))?;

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
            let pat = Box::new(transform_pat(*pat, code_env)?);
            let guard = Box::new(transform_expr(*guard, code_env)?);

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
                Some((at, pat)) => Some((at, Box::new(transform_pat(*pat, code_env)?))),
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
        syn::Pat::Macro(pat_macro) => {
            if is_heap_call_macro(&pat_macro.mac) {
                return syn::Result::Err(syn::Error::new(
                    pat_macro.span(),
                    "heap_call!() cannot be used in a pattern binding position.",
                ));
            }
            syn::Pat::Macro(pat_macro)
        }
        syn::Pat::Or(syn::PatOr {
            attrs,
            leading_vert,
            cases,
        }) => {
            let mut transformed: Punctuated<syn::Pat, Or> = Punctuated::new();
            for case in cases.into_iter() {
                let case = transform_pat(case, code_env)?;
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
            let pat = Box::new(transform_pat(*pat, code_env)?);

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
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
                None => None,
            };
            let end = match end {
                Some(expr) => Some(Box::new(transform_expr(*expr, code_env)?)),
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
            let pat = Box::new(transform_pat(*pat, code_env)?);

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
                let pat = transform_pat(pat, code_env)?;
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
                    pat: Box::new(transform_pat(*pat, code_env)?),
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
                let elem = transform_pat(elem, code_env)?;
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
                let elem = transform_pat(elem, code_env)?;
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
            let pat = Box::new(transform_pat(*pat, code_env)?);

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

/// Generates an error message for when heap_call! is used in an
/// incompatible environment
fn heap_call_macro_error(span: proc_macro2::Span, problem_env: ProblemCodeEnv) -> syn::Error {
    let err_msg: &str = match problem_env {
        ProblemCodeEnv::Closure => {
            "Unfortuntately you cannot use heap_call!() inside of a closure. \
			Calling a closure implicitly adds a call onto the stack, just like a normal function. \
			Therefore, we cannot transform the closure into something that is stack safe. \
			If you are calling this inside an iterator -- map() for example -- we recommend refactoring this \
			portion of the logic into a for loop, which is stack safe. "
        }
        ProblemCodeEnv::Const => {
            "heap_call!() does not work inside a compile-time constant expression. \
			We take advantage of Rust's async and future system to ensure stack safety. \
			As futures cannot be polled in a const environment, heap_call!() cannot be used here."
        }
    };

    syn::Error::new(span, err_msg)
}

fn heap_call_nested_macro_error(span: proc_macro2::Span) -> syn::Error {
    syn::Error::new(
        span,
        "Nesting heap_call! inside another macro is not supported. \
         Please bind the result to a local variable first. i.e:
	     `let x = heap_call!(foo());
	     let my_arr = vec![x];`
		 NOT
		`let my_arr = vec![heap_call!(foo())];`",
    )
}

/// Rewrites the call inside `heap_call!(..)` into `spawner.heapify(<name>_async_heap(.., spawner.clone())).await`
fn transform_heap_call(
    tokens: proc_macro2::TokenStream,
    attrs: Vec<syn::Attribute>,
    code_env: HeapMasterCodeEnv,
) -> syn::Result<syn::Expr> {
    let expr: syn::Expr = syn::parse2(tokens)?;
    let spawner = syn::Ident::new(SPAWNER_IDENT, Span::call_site());

    match expr {
        syn::Expr::Call(mut call) => {
            let call_span = call.span();
            let syn::Expr::Path(expr_path) = &mut *call.func else {
                return syn::Result::Err(syn::Error::new(
                    call_span,
                    "heap_master can only transform calls made through a path (e.g. foo(1) or Self::foo(1)). \
                     Calls through a variable are not supported (e.g. let x = foo; x(1);)",
                ));
            };
            let path_span = expr_path.span();
            let Some(last) = expr_path.path.segments.last_mut() else {
                return syn::Result::Err(syn::Error::new(path_span, "Empty path in heap_call!()"));
            };
            last.ident = generate_async_heap_fn_ident(&last.ident);

            let mut transformed_args: Punctuated<Expr, Token![,]> = Punctuated::new();
            for arg in call.args.into_iter() {
                let expr = transform_expr(arg, code_env)?;
                transformed_args.push(expr);
            }
            transformed_args.push(parse_quote!(#spawner.clone()));
            call.args = transformed_args;

            syn::Result::Ok(parse_quote!(unsafe { #(#attrs)* #spawner.heapify(#call).await } ))
        }
        syn::Expr::MethodCall(mut method_call) => {
            method_call.method = generate_async_heap_fn_ident(&method_call.method);

            method_call.receiver = Box::new(transform_expr(*method_call.receiver, code_env)?);

            let mut transformed_args: Punctuated<Expr, Token![,]> = Punctuated::new();
            for arg in method_call.args {
                let expr = transform_expr(arg, code_env)?;
                transformed_args.push(expr);
            }
            transformed_args.push(parse_quote!(#spawner.clone()));
            method_call.args = transformed_args;

            syn::Result::Ok(
                parse_quote!( unsafe { #(#attrs)* #spawner.heapify(#method_call).await }),
            )
        }
        other => syn::Result::Err(syn::Error::new(
            other.span(),
            "Code inside heap_call!() must be a function (e.g. foo()) or method (e.g. x.foo()) call.",
        )),
    }
}

/// Transforms a stmt_macro into the appropriate call
fn transform_stmt_macro(
    stmt_macro: syn::StmtMacro,
    code_env: HeapMasterCodeEnv,
) -> syn::Result<syn::Stmt> {
    let transformed_stmt_macro: syn::Stmt = if is_heap_call_macro(&stmt_macro.mac) {
        if let Some(problem_env) = code_env.get_env() {
            return syn::Result::Err(heap_call_macro_error(stmt_macro.span(), problem_env));
        }
        let expr = transform_heap_call(stmt_macro.mac.tokens, stmt_macro.attrs, code_env)?;
        syn::Stmt::Expr(expr, stmt_macro.semi_token)
    } else {
        if contains_heap_call_invocation(&stmt_macro.mac.tokens) {
            return syn::Result::Err(heap_call_nested_macro_error(stmt_macro.span()));
        }
        syn::Stmt::Macro(stmt_macro)
    };

    syn::Result::Ok(transformed_stmt_macro)
}

fn transform_expr_macro(
    expr_macro: syn::ExprMacro,
    code_env: HeapMasterCodeEnv,
) -> syn::Result<syn::Expr> {
    let transformed_expr_macro = if is_heap_call_macro(&expr_macro.mac) {
        if let Some(problem_env) = code_env.get_env() {
            return syn::Result::Err(heap_call_macro_error(expr_macro.span(), problem_env));
        }
        transform_heap_call(expr_macro.mac.tokens, expr_macro.attrs, code_env)?
    } else {
        if contains_heap_call_invocation(&expr_macro.mac.tokens) {
            return syn::Result::Err(heap_call_nested_macro_error(expr_macro.span()));
        }
        syn::Expr::Macro(expr_macro)
    };

    syn::Result::Ok(transformed_expr_macro)
}

/// Given a [``Macro``] object, determines whether the macro is a "heap_call!" invocation
fn is_heap_call_macro(mac: &syn::Macro) -> bool {
    let syn::Macro { path, .. } = mac;
    let last = path.segments.last();

    let Some(last_seg) = last else { return false };

    if last_seg.ident == "heap_call" {
        return true;
    }

    false
}

fn contains_heap_call_invocation(tokens: &proc_macro2::TokenStream) -> bool {
    tokens
        .clone()
        .into_iter()
        .any(|token_tree| match token_tree {
            proc_macro2::TokenTree::Ident(id) => id == "heap_call",
            proc_macro2::TokenTree::Group(g) => contains_heap_call_invocation(&g.stream()),
            _ => false,
        })
}
