use proc_macro2::Span;
use syn::{
    parse_quote,
    visit_mut::{self, VisitMut},
};

const ELIDED_LIFETIME: &str = "'__elided";

/// Replaces every elided lifetime it visits with `lifetime`, counting the replacements
struct ElidedLifetimes {
    lifetime: syn::Lifetime,
    count: usize,
}

impl VisitMut for ElidedLifetimes {
    fn visit_type_reference_mut(&mut self, ty_ref: &mut syn::TypeReference) {
        if ty_ref.lifetime.is_none() {
            ty_ref.lifetime = Some(self.lifetime.clone());
            self.count += 1;
        }
        visit_mut::visit_type_reference_mut(self, ty_ref);
    }

    fn visit_lifetime_mut(&mut self, lifetime: &mut syn::Lifetime) {
        if lifetime.ident == "_" {
            *lifetime = self.lifetime.clone();
            self.count += 1;
        }
    }

    // Function types have their own ellision rules and scopes, do not visit
    fn visit_type_fn_ptr_mut(&mut self, _: &mut syn::TypeFnPtr) {}
    fn visit_parenthesized_generic_arguments_mut(
        &mut self,
        _: &mut syn::ParenthesizedGenericArguments,
    ) {
    }
}

// Explicitly introduces lifetimes in the case when there is one elided input lifetime and one or more elided output lifetimes.
// Rust automatically infers lifetimes in this case, however, adding the __heap_spawner parameter breaks this inference.
// Therefore, lifetimes must be stated explicitly.
pub(crate) fn qualify_elided_lifetimes(sig: &mut syn::Signature) {
    // Lifetime elision rule: if `self` is present, all output references are given the same lifetime as `self`
    if sig.receiver().is_some() {
        return;
    }

    let mut visitor = ElidedLifetimes {
        lifetime: syn::Lifetime::new(ELIDED_LIFETIME, Span::call_site()),
        count: 0,
    };

    let mut inputs = sig.inputs.clone();
    for fn_arg in inputs.iter_mut() {
        visitor.visit_fn_arg_mut(fn_arg);
    }
    if visitor.count != 1 {
        return;
    }

    visitor.count = 0;
    visitor.visit_return_type_mut(&mut sig.output);
    if visitor.count == 0 {
        return;
    }

    sig.inputs = inputs;
    let lifetime = &visitor.lifetime;
    sig.generics.params.push(parse_quote!(#lifetime));
}
