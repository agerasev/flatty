use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    visit_mut::{self, VisitMut},
    Data, DeriveInput, Fields, Path, PathSegment,
};

/// Field types recur in the initializer and view impls. Inside those impls
/// `Self` would denote a different type, potentially changing a field's
/// layout or its validation requirements.
pub fn resolve_self(input: &mut DeriveInput) {
    struct Resolve(PathSegment);

    impl VisitMut for Resolve {
        fn visit_path_mut(&mut self, path: &mut Path) {
            visit_mut::visit_path_mut(self, path);
            if path.leading_colon.is_none() && path.segments[0].ident == "Self" {
                path.segments[0] = self.0.clone();
            }
        }
    }

    let ident = &input.ident;
    let (_, args, _) = input.generics.split_for_impl();
    let args = args.as_turbofish();
    let path: Path = syn::parse_quote!(#ident #args);
    Resolve(path.segments[0].clone()).visit_derive_input_mut(input);
}

pub fn where_clause(input: &DeriveInput, bound: TokenStream, last_bound: Option<TokenStream>) -> TokenStream {
    let existing = input.generics.where_clause.iter().flat_map(|w| &w.predicates);
    let mut predicates = Vec::new();
    let mut collect = |fields: &Fields| {
        for (i, field) in fields.iter().enumerate() {
            let ty = &field.ty;
            let bounds = if i + 1 == fields.len() {
                last_bound.as_ref().unwrap_or(&bound)
            } else {
                &bound
            };
            predicates.push(quote! { #ty: #bounds });
        }
    };
    match &input.data {
        Data::Struct(data) => collect(&data.fields),
        Data::Enum(data) => data.variants.iter().for_each(|v| collect(&v.fields)),
        Data::Union(_) => unreachable!(),
    }
    quote! { where #(#existing,)* #(#predicates,)* }
}
