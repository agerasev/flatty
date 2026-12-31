use crate::{
    context::in_child,
    items::{base, enum_traits::Derives},
    utils::generic,
    Context,
};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DataEnum, DeriveInput, Fields, Ident};

pub fn is_c_like(input: &DeriveInput) -> bool {
    if let Data::Enum(data) = &input.data {
        data.variants.iter().all(|var| var.fields.is_empty())
    } else {
        panic!("Enum is expected")
    }
}

/// Pair each field with one field of the first variant, ignoring names and
/// order. This only selects the representation. For generic inputs rustc
/// must also check that the matched bindings have the same types.
pub fn matching_fields(data: &DataEnum) -> Option<TokenStream> {
    let first = &data.variants.first()?.fields;
    let mut patterns = Vec::new();
    for variant in &data.variants {
        if variant.fields.len() != first.len() {
            return None;
        }
        let name = &variant.ident;
        let mut available: Vec<_> = first.iter().enumerate().collect();
        let mut bindings = Vec::new();
        for (i, field) in variant.fields.iter().enumerate() {
            let pos = available.iter().position(|(_, other)| field.ty == other.ty)?;
            let (index, _) = available.swap_remove(pos);
            let member = base::member(field, i);
            let binding = format_ident!("__flatty_field_{index}");
            bindings.push(quote! { #member: #binding });
        }
        patterns.push(quote! { Self::#name { #(#bindings,)* } });
    }
    Some(quote! { #(#patterns)|* })
}

/// Parameterize views by the borrowed fields. The concrete types are supplied
/// by FlatEnum in the declaring scope, including for function-local items.
pub fn views(ctx: &Context, input: &DeriveInput, derives: &Derives) -> TokenStream {
    let vis = in_child(&input.vis);
    if ctx.fieldless() {
        // The module cannot name a function-local enum via super::.
        let (params, args, _) = input.generics.split_for_impl();
        return quote! {
            #[doc(hidden)]
            #vis trait Fieldless #params { type Enum; }
            #vis type Ref #params = <Tag as Fieldless #args>::Enum;
            #vis type Mut #params = Ref #args;
        };
    }
    let Data::Enum(data) = &input.data else { unreachable!() };
    let make = |name: Ident, mutable: bool| {
        let mut_ = mutable.then(|| quote!(mut));
        let mut params = Vec::new();
        let variants = data
            .variants
            .iter()
            .map(|variant| {
                let var = &variant.ident;
                let fields = variant.fields.iter().map(|field| {
                    let param = format_ident!("F{}", params.len());
                    let label = field.ident.as_ref().map(|ident| quote!(#ident:));
                    let ty = quote!(#label &'a #mut_ #param);
                    params.push(param);
                    ty
                });
                match variant.fields {
                    Fields::Unit => quote!(#var),
                    Fields::Named(_) => quote!(#var { #(#fields),* }),
                    Fields::Unnamed(_) => quote!(#var( #(#fields),* )),
                }
            })
            .collect::<Vec<_>>();
        quote! {
            #[allow(dead_code)]
            #vis enum #name<'a, #(#params: ?::core::marker::Sized),*> {
                #(#variants),*
            }
        }
    };
    let attrs = derives.view_attrs();
    let shared = make(format_ident!("Ref"), false);
    let exclusive = make(format_ident!("Mut"), true);
    quote! { #attrs #shared #exclusive }
}

fn view_body(ctx: &Context, input: &DeriveInput, mutable: bool, ref_ident: Ident) -> TokenStream {
    if ctx.fieldless() {
        return quote!(self);
    }
    let module = &ctx.module;
    let tag = quote!(#module::Tag);
    let Data::Enum(data) = &input.data else { unreachable!() };
    let variants = data.variants.iter().enumerate().map(|(index, variant)| {
        let name = &variant.ident;
        if !ctx.stored() {
            let members = variant.fields.iter().enumerate().map(|(i,f)| base::member(f,i));
            let fields = members.enumerate().map(|(i, member)| {
                let binding = format_ident!("__flatty_field_{i}");
                quote! { #member: #binding }
            }).collect::<Vec<_>>();
            return quote! {
                Self::#name { #(#fields,)* } => #module::#ref_ident::#name { #(#fields,)* }
            };
        }
        let layout = base::layout_ident(index);
        let parts: Vec<_> = (0..variant.fields.len()).map(|i| format_ident!("__flatty_part_{i}")).collect();
        let prepare = if variant.fields.is_empty() {
            quote! {}
        } else if mutable {
            quote! {
                let data = unsafe { #module::storage::Storage::data_mut(&mut self.storage) };
                let [#(#parts),*] = ::flatty::utils::layout::Fields::split_mut(&Self::#layout, data);
            }
        } else {
            quote! { let data = #module::storage::Storage::data(&self.storage); }
        };
        let fields = variant.fields.iter().enumerate().map(|(i, field)| {
            let ty = &field.ty;
            let label = field.ident.as_ref().map(|name| quote! { #name: });
            let value = if mutable {
                let part = &parts[i];
                quote! { <#ty as ::flatty::traits::FlatLayout>::from_mut_uninit_bytes_unchecked(#part) }
            } else {
                quote! { <#ty as ::flatty::traits::FlatLayout>::from_uninit_bytes_unchecked(&data[Self::#layout.offsets[#i]..]) }
            };
            quote! { #label unsafe { #value } }
        });
        let result = match &variant.fields {
            Fields::Unit => quote! {},
            Fields::Named(_) => quote! { { #(#fields),* } },
            Fields::Unnamed(_) => quote! { ( #(#fields),* ) },
        };
        quote! {
            #tag::#name => {
                #prepare
                #module::#ref_ident::#name #result
            }
        }
    });
    let source = if ctx.stored() {
        quote! { #module::storage::Storage::tag(&self.storage) }
    } else {
        quote! { self }
    };
    quote! { match #source { #(#variants),* } }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let name = &input.ident;
    let module = &ctx.module;
    let (params, args, _) = input.generics.split_for_impl();
    let bounds = generic::where_clause(
        input,
        quote!(::flatty::Flat + ::core::marker::Sized),
        (!ctx.info.sized).then(|| quote!(::flatty::Flat)),
    );
    let (aliases, shared, exclusive) = if ctx.fieldless() {
        (
            quote! { impl #params #module::Fieldless #args for #module::Tag #bounds { type Enum = #name #args; } },
            quote!(&'__flatty_a Self),
            quote!(&'__flatty_a mut Self),
        )
    } else {
        let types = data
            .variants
            .iter()
            .flat_map(|v| &v.fields)
            .map(|field| &field.ty)
            .collect::<Vec<_>>();
        (
            quote! {},
            quote!(#module::Ref<'__flatty_a, #(#types),*>),
            quote!(#module::Mut<'__flatty_a, #(#types),*>),
        )
    };
    let tag = if ctx.stored() {
        quote! { self.storage.tag() }
    } else {
        let variants = data.variants.iter().map(|v| &v.ident);
        quote! { match self { #(Self::#variants { .. } => #module::Tag::#variants,)* } }
    };
    let view = view_body(ctx, input, false, format_ident!("Ref"));
    let view_mut = view_body(ctx, input, true, format_ident!("Mut"));
    quote! {
        #aliases
        impl #params ::flatty::FlatEnum for #name #args #bounds {
            type Tag = #module::Tag;
            type Ref<'__flatty_a> = #shared where Self: '__flatty_a;
            type Mut<'__flatty_a> = #exclusive where Self: '__flatty_a;

            fn tag(&self) -> <Self as ::flatty::FlatEnum>::Tag { #tag }
            fn view(&self) -> <Self as ::flatty::FlatEnum>::Ref<'_> { #view }
            fn view_mut(&mut self) -> <Self as ::flatty::FlatEnum>::Mut<'_> { #view_mut }
        }
    }
}
