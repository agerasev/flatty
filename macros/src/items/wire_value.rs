use crate::{items::base, Context};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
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
    // These are layout requirements on the type itself, including its
    // constructors and field views, even in a generic instantiation.
    for field in data.variants.iter().flat_map(|v| &v.fields) {
        let ty = &field.ty;
        input.generics.make_where_clause().predicates.push(parse_quote! {
            #ty: ::flatty::Wire + ::core::marker::Sized
        });
    }

    // Equality, hashing and formatting describe the active fields. Reserved
    // bytes in a validated input may contain arbitrary initialized data.
    let mut views = Vec::new();
    for attr in core::mem::take(&mut input.attrs) {
        if !attr.path.is_ident("derive") {
            input.attrs.push(attr);
            continue;
        }
        let mut storage = Vec::new();
        for path in attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)? {
            match path.segments.last().unwrap().ident.to_string().as_str() {
                "Default" => ctx.info.default = true,
                "Debug" | "PartialEq" | "Eq" | "Hash" | "PartialOrd" | "Ord" => views.push(path),
                _ => storage.push(path),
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
    let (params, args, bounds) = input.generics.split_for_impl();
    let mut result = quote! {
        impl #params #name #args #bounds {
            /// Build an initialized fixed-width message by value.
            pub fn new(init: impl ::flatty::Emplacer<Self>) -> ::core::result::Result<Self, ::flatty::Error> {
                let mut value = ::core::mem::MaybeUninit::<Self>::uninit();
                // SAFETY: The entire destination is aligned and writable.
                // Emplacer initializes a valid Self on success.
                let storage = unsafe {
                    ::core::slice::from_raw_parts_mut(value.as_mut_ptr().cast(), ::core::mem::size_of::<Self>())
                };
                <Self as ::flatty::FlatLayout>::new_in_place(storage, init)?;
                ::core::result::Result::Ok(unsafe { value.assume_init() })
            }
        }
    };
    if let Some(index) = ctx.default_variant {
        let Data::Enum(data) = &input.data else { unreachable!() };
        let variant = &data.variants[index];
        let init = format_ident!("{}Init{}", name, variant.ident);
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
        let (params, _, bounds) = generics.split_for_impl();
        result.extend(quote! {
            impl #params ::core::default::Default for #name #args #bounds {
                fn default() -> Self {
                    Self::new(#init { #(#fields),* }).expect("sized fields fit in their variant")
                }
            }
        });
    }
    let view = ctx.idents.ref_.as_ref().unwrap();
    let mut view_generics = input.generics.clone();
    view_generics.params.insert(0, parse_quote!('__flatty_view));
    let (_, view_args, _) = view_generics.split_for_impl();
    for path in &derives.0 {
        let (trait_, method) = match path.segments.last().unwrap().ident.to_string().as_str() {
            "Debug" => (
                quote!(::core::fmt::Debug),
                quote! {
                    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                        ::core::fmt::Debug::fmt(&self.as_ref(), f)
                    }
                },
            ),
            "PartialEq" => (
                quote!(::core::cmp::PartialEq),
                quote! {
                    fn eq(&self, other: &Self) -> ::core::primitive::bool {
                        ::core::cmp::PartialEq::eq(&self.as_ref(), &other.as_ref())
                    }
                },
            ),
            "Eq" => (quote!(::core::cmp::Eq), quote! {}),
            "Hash" => (
                quote!(::core::hash::Hash),
                quote! {
                    fn hash<__FlattyHasher: ::core::hash::Hasher>(&self, state: &mut __FlattyHasher) {
                        ::core::hash::Hash::hash(&self.as_ref(), state)
                    }
                },
            ),
            "PartialOrd" => (
                quote!(::core::cmp::PartialOrd),
                quote! {
                    fn partial_cmp(&self, other: &Self) -> ::core::option::Option<::core::cmp::Ordering> {
                        ::core::cmp::PartialOrd::partial_cmp(&self.as_ref(), &other.as_ref())
                    }
                },
            ),
            "Ord" => (
                quote!(::core::cmp::Ord),
                quote! {
                    fn cmp(&self, other: &Self) -> ::core::cmp::Ordering {
                        ::core::cmp::Ord::cmp(&self.as_ref(), &other.as_ref())
                    }
                },
            ),
            _ => unreachable!(),
        };
        let mut generics = input.generics.clone();
        generics.make_where_clause().predicates.push(parse_quote! {
            for<'__flatty_view> #view #view_args: #trait_
        });
        let (params, _, bounds) = generics.split_for_impl();
        result.extend(quote! {
            impl #params #trait_ for #name #args #bounds { #method }
        });
    }
    result
}
