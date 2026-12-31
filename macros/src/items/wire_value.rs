use crate::{items::base, utils::generic, Context};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{parse_quote, punctuated::Punctuated, Data, DeriveInput, Path, Token};

#[derive(Default)]
pub struct Derives(Vec<Path>);

impl Derives {
    pub fn view_attrs(&self) -> TokenStream {
        let paths = &self.0;
        if paths.is_empty() {
            return quote! {};
        }
        quote! { #[derive(#(#paths),*)] }
    }
}

pub fn prepare(ctx: &mut Context, input: &mut DeriveInput) -> syn::Result<Derives> {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let sized_wire = ctx.info.sized && ctx.info.wire;
    if sized_wire {
        // The entire fixed-width payload must be safe to expose as bytes.
        for field in data.variants.iter().flat_map(|v| &v.fields) {
            let ty = &field.ty;
            input.generics.make_where_clause().predicates.push(parse_quote! {
                #ty: ::flatty::Wire + ::core::marker::Sized
            });
        }
    }

    // Equality, hashing and formatting describe the active fields. Reserved
    // bytes in a validated input may contain arbitrary initialized data.
    let mut views = Vec::new();
    for attr in core::mem::take(&mut input.attrs) {
        if !attr.path().is_ident("derive") {
            input.attrs.push(attr);
            continue;
        }
        let mut storage = Vec::new();
        for path in attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)? {
            match path.segments.last().unwrap().ident.to_string().as_str() {
                "Default" if ctx.info.sized => ctx.info.default = true,
                "Default" => {
                    return Err(syn::Error::new_spanned(
                        path,
                        "Default requires a sized type. Use #[flat(sized = false, default = true)] to generate FlatDefault",
                    ))
                }
                "Debug" | "PartialEq" | "Eq" | "Hash" | "PartialOrd" | "Ord" if !ctx.info.sized || sized_wire => {
                    views.push(path)
                }
                _ if ctx.info.sized => storage.push(path),
                _ => return Err(syn::Error::new_spanned(path, "unsupported derive on an unsized flat enum")),
            }
        }
        if !storage.is_empty() {
            input.attrs.push(parse_quote!(#[derive(#(#storage),*)]));
        }
    }
    Ok(Derives(views))
}

pub fn impls(ctx: &Context, input: &DeriveInput, derives: &Derives) -> TokenStream {
    let name = &input.ident;
    let Data::Enum(data) = &input.data else { unreachable!() };
    let (_, args, _) = input.generics.split_for_impl();
    let mut result = TokenStream::new();
    if let Some(index) = ctx.default_variant.filter(|_| ctx.info.sized) {
        let variant = &data.variants[index];
        let module = &ctx.module;
        let var = &variant.ident;
        let mut generics = input.generics.clone();
        let fields = variant
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let ty = &field.ty;
                generics
                    .make_where_clause()
                    .predicates
                    .push(parse_quote!(#ty: ::core::default::Default));
                let member = base::member(field, i);
                quote! { #member: <#ty as ::core::default::Default>::default() }
            })
            .collect::<Vec<_>>();
        let value = if ctx.stored() {
            quote! {
                <Self as ::flatty::FlatLayout>::from_init(#module::init::#var { #(#fields),* })
                    .expect("sized fields fit in their variant")
            }
        } else {
            quote! { Self::#var { #(#fields),* } }
        };
        let (params, _, bounds) = generics.split_for_impl();
        result.extend(quote! {
            impl #params ::core::default::Default for #name #args #bounds {
                fn default() -> Self { #value }
            }
        });
    }
    for path in &derives.0 {
        let (trait_, method) = match path.segments.last().unwrap().ident.to_string().as_str() {
            "Debug" => (
                quote!(::core::fmt::Debug),
                quote! {
                    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                        ::core::fmt::Debug::fmt(&::flatty::FlatEnum::view(self), f)
                    }
                },
            ),
            "PartialEq" => (
                quote!(::core::cmp::PartialEq),
                quote! {
                    fn eq(&self, other: &Self) -> ::core::primitive::bool {
                        ::core::cmp::PartialEq::eq(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            "Eq" => (quote!(::core::cmp::Eq), quote! {}),
            "Hash" => (
                quote!(::core::hash::Hash),
                quote! {
                    fn hash<__FlattyHasher: ::core::hash::Hasher>(&self, state: &mut __FlattyHasher) {
                        ::core::hash::Hash::hash(&::flatty::FlatEnum::view(self), state)
                    }
                },
            ),
            "PartialOrd" => (
                quote!(::core::cmp::PartialOrd),
                quote! {
                    fn partial_cmp(&self, other: &Self) -> ::core::option::Option<::core::cmp::Ordering> {
                        ::core::cmp::PartialOrd::partial_cmp(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            "Ord" => (
                quote!(::core::cmp::Ord),
                quote! {
                    fn cmp(&self, other: &Self) -> ::core::cmp::Ordering {
                        ::core::cmp::Ord::cmp(&::flatty::FlatEnum::view(self), &::flatty::FlatEnum::view(other))
                    }
                },
            ),
            _ => unreachable!(),
        };
        let (params, _, _) = input.generics.split_for_impl();
        let bounds = generic::where_clause(
            input,
            quote!(::flatty::Flat + ::core::marker::Sized + #trait_),
            (!ctx.info.sized).then(|| quote!(::flatty::Flat + #trait_)),
        );
        result.extend(quote! {
            impl #params #trait_ for #name #args #bounds { #method }
        });
    }
    result
}
