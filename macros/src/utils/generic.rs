use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields};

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
