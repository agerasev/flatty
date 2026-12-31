use crate::{context::in_child, items::base, utils::generic, Context};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{spanned::Spanned, Data, DeriveInput, Field, Fields, Generics, Ident, Index, Visibility};

struct Param<'a> {
    ident: Ident,
    field: &'a Field,
    bound: TokenStream,
}

impl<'a> Param<'a> {
    fn new(ident: Ident, field: &'a Field) -> Self {
        let ty = &field.ty;
        Param {
            ident,
            field,
            bound: quote! { ::flatty::Emplacer<#ty> },
        }
    }
}

fn fields_params<'a>(fields: &'a Fields, prefix: &str) -> Vec<Param<'a>> {
    fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let ident = Ident::new(&format!("{prefix}__{i}"), field.span());
            Param::new(ident, field)
        })
        .collect()
}

fn data_params<'a: 'b, 'b>(data: &'a Data, prefix: &'b str) -> Vec<Vec<Param<'a>>> {
    match data {
        Data::Struct(struct_) => vec![fields_params(&struct_.fields, prefix)],
        Data::Enum(enum_) => enum_
            .variants
            .iter()
            .enumerate()
            .map(|(index, var)| {
                let prefix = format!("{prefix}__{index}");
                fields_params(&var.fields, &prefix)
            })
            .collect(),
        Data::Union(..) => unimplemented!(),
    }
}

fn make_args<'a, 'b: 'a, I: Iterator<Item = &'a Param<'b>>>(params: I) -> TokenStream {
    let names = params.map(|param| &param.ident);
    quote! { #(#names,)* }
}

fn extend_params<'a, 'b: 'a, I: Iterator<Item = &'a Param<'b>>>(orig: &Generics, add: I) -> TokenStream {
    let mut generics = orig.clone();
    for param in add {
        let (ident, bound) = (&param.ident, &param.bound);
        generics.params.push(syn::parse_quote!(#ident: #bound));
    }
    let (params, _, _) = generics.split_for_impl();
    quote! { #params }
}

pub fn struct_(input: &DeriveInput) -> TokenStream {
    fn collect_fields(
        fields: &Fields,
        params: &[Param],
        visibility: impl Fn(&Field) -> Visibility,
    ) -> (TokenStream, TokenStream) {
        let items = params.iter().map(|param| {
            let ty = &param.ident;
            let vis = visibility(param.field);
            let name = param.field.ident.as_ref().map(|ident| quote! { #ident: });
            quote! { #vis #name #ty, }
        });
        match fields {
            Fields::Unit => (quote! {}, quote! {;}),
            Fields::Unnamed(_) => (quote! { ( #(#items)* ) }, quote! {;}),
            Fields::Named(_) => (quote! { { #(#items)* } }, quote! {}),
        }
    }

    let vis = in_child(&input.vis);
    let params = data_params(&input.data, "");
    let args = make_args(params.iter().flatten());
    match &input.data {
        Data::Struct(data) => {
            let (body, semi) = collect_fields(&data.fields, &params[0], |field| in_child(&field.vis));
            quote! {
                #[allow(non_camel_case_types)]
                #vis struct Init<#args> #body #semi
            }
        }
        Data::Enum(data) => {
            let variant_vis = in_child(&vis);
            let mut items = TokenStream::new();
            let mut variants = TokenStream::new();
            for (var, fields) in data.variants.iter().zip(&params) {
                let name = &var.ident;
                let (body, _) = collect_fields(&var.fields, fields, |_| Visibility::Inherited);
                variants.extend(quote! { #name #body, });

                let var_args = make_args(fields.iter());
                let (body, semi) = collect_fields(&var.fields, fields, |_| variant_vis.clone());
                items.extend(quote! {
                    #variant_vis struct #name<#var_args> #body #semi
                });
            }

            quote! {
                #[allow(non_camel_case_types)]
                #vis enum Init<#args> { #variants }

                #[allow(non_camel_case_types)]
                #vis mod init { #items }
            }
        }
        Data::Union(_) => unreachable!(),
    }
}

// Use the same offsets as FlatLayout::size. Only the active tail can have
// a variable length, and its hint may be unknown or too large to represent.
fn size_hint(ctx: &Context, input: &DeriveInput, variant: Option<usize>) -> TokenStream {
    let name = &input.ident;
    let (_, args, _) = input.generics.split_for_impl();
    let target = quote!(#name #args);
    let payload = |index: usize, fields: &Fields, pattern: Option<&Ident>| {
        let head = match input.data {
            Data::Struct(_) => quote!(0usize),
            _ => quote!(<#target>::DATA_OFFSET),
        };
        let mut binding = quote!();
        let result = if let Some(last) = fields.iter().next_back() {
            let i = fields.len() - 1;
            let member = base::member(last, i);
            let layout = base::layout_ident(index);
            let ty = &last.ty;
            let tail = if pattern.is_some() {
                binding = quote!(#member: __tail,);
                quote!(__tail)
            } else {
                quote!(&self.#member)
            };
            quote! {
                #head.checked_add(<#target>::#layout.offsets[#i])?
                    .checked_add(<_ as ::flatty::Emplacer<#ty>>::size_hint(#tail)?)?
                    .checked_next_multiple_of(<#target as ::flatty::FlatLayout>::ALIGN)
            }
        } else {
            quote!(::core::option::Option::Some(#head))
        };
        if let Some(ident) = pattern {
            quote!(Self::#ident { #binding .. } => #result,)
        } else {
            result
        }
    };
    let body = if ctx.info.sized {
        quote!(::core::option::Option::Some(::core::mem::size_of::<#target>()))
    } else {
        match (&input.data, variant) {
            (Data::Struct(data), _) => payload(0, &data.fields, None),
            (Data::Enum(data), Some(i)) => payload(i, &data.variants[i].fields, None),
            (Data::Enum(data), None) => {
                let arms = data
                    .variants
                    .iter()
                    .enumerate()
                    .map(|(i, v)| payload(i, &v.fields, Some(&v.ident)));
                quote!(match self { #(#arms)* })
            }
            _ => unreachable!(),
        }
    };
    quote! {
        fn size_hint(&self) -> ::core::option::Option<::core::primitive::usize> {
            #body
        }
    }
}

pub fn impl_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    fn collect_fields<F: Fn(usize, &Field) -> TokenStream>(fields: &Fields, layout: TokenStream, get_item: F) -> TokenStream {
        if fields.is_empty() {
            return quote! {};
        }
        let slices: Vec<_> = (0..fields.len()).map(|i| format_ident!("__flatty_slice_{i}")).collect();
        let writes = fields.iter().enumerate().map(|(i, f)| {
            let item = get_item(i, f);
            let ty = &f.ty;
            let slice = &slices[i];
            quote! {
                unsafe { <_ as ::flatty::Emplacer<#ty>>::emplace_unchecked(#item, #slice) }
                    .map_err(|e| e.offset(__flatty_offset + __layout.offsets[#i]))?;
            }
        });
        quote! {
            let __layout = &#layout;
            ::flatty::utils::layout::Fields::check_len(__layout, <[_]>::len(__flatty_bytes), __flatty_offset)?;
            let [#(#slices),*] = ::flatty::utils::layout::Fields::split_mut(__layout, __flatty_bytes);
            #(#writes)*
        }
    }

    let self_ident = &input.ident;
    let module = &ctx.module;
    let init_ident = quote!(#module::Init);

    let (_, self_args, _) = input.generics.split_for_impl();
    let where_clause = generic::where_clause(
        input,
        quote! { ::flatty::Flat + ::core::marker::Sized },
        (!ctx.info.sized).then(|| quote! { ::flatty::Flat }),
    );

    let init_params = data_params(&input.data, "");

    let body = match &input.data {
        Data::Struct(data) => {
            let layout = base::layout_ident(0);
            let body = collect_fields(&data.fields, quote! { <#self_ident #self_args>::#layout }, |i, f| {
                let item = base::member(f, i);
                quote! { __flatty_init.#item }
            });
            quote! {
                let __flatty_offset = 0;
                #body
            }
        }
        Data::Enum(data) => {
            let tag_ident = quote!(#module::Tag);
            let items = data.variants.iter().enumerate().map(|(idx, var)| {
                let ident = &var.ident;
                let members = var.fields.iter().enumerate().map(|(i, f)| base::member(f, i));
                let bindings = (0..var.fields.len())
                    .map(|i| format_ident!("__flatty_field_{i}"))
                    .collect::<Vec<_>>();
                let payload = (!var.fields.is_empty()).then(|| {
                    let layout = base::layout_ident(idx);
                    let limit = ctx.info.sized.then(|| {
                        quote! {
                            // A custom initializer for the last field must not see the reserve.
                            let __flatty_bytes = &mut __flatty_bytes[..<#self_ident #self_args>::#layout.min_size];
                        }
                    });
                    let body = collect_fields(&var.fields, quote! { <#self_ident #self_args>::#layout }, |i, _| {
                        let binding = &bindings[i];
                        quote! { #binding }
                    });
                    quote! {
                        let __flatty_offset = <#self_ident #self_args>::DATA_OFFSET;
                        let __flatty_bytes = &mut __flatty_bytes[__flatty_offset..];
                        #limit
                        #body
                    }
                });
                quote! {
                    #init_ident::#ident { #(#members: #bindings,)* } => {
                        unsafe {
                            <#tag_ident as ::flatty::Emplacer<#tag_ident>>::emplace_unchecked(
                                #tag_ident::#ident, __flatty_bytes,
                            )?;
                        }
                        #payload
                    }
                }
            });
            quote! { match __flatty_init { #(#items),* } }
        }
        _ => unimplemented!(),
    };

    let mut impls = quote! {};
    if let Data::Enum(data) = &input.data {
        for (i, var) in data.variants.iter().enumerate() {
            let var_ident = &var.ident;
            let var_init_ident = quote!(#module::init::#var_ident);

            let params = fields_params(&var.fields, "");
            let args = make_args(params.iter());
            let all_params = extend_params(&input.generics, params.iter());

            let mut init_args = quote! {};
            for (j, ref_params) in init_params.iter().enumerate() {
                let ia = if i != j {
                    (0..(ref_params.len())).fold(quote! {}, |a, _| {
                        quote! { #a !, }
                    })
                } else {
                    make_args(params.iter())
                };
                init_args = quote! { #init_args #ia };
            }

            let body = match &var.fields {
                Fields::Unit => quote! {},
                Fields::Unnamed(fields) => {
                    let items = fields.unnamed.iter().enumerate().fold(quote! {}, |a, (i, _)| {
                        let index = Index::from(i);
                        quote! { #a this.#index, }
                    });
                    quote! { (#items) }
                }
                Fields::Named(fields) => {
                    let items = fields.named.iter().fold(quote! {}, |a, f| {
                        let ident = f.ident.as_ref().unwrap();
                        quote! { #a #ident: this.#ident, }
                    });
                    quote! { { #items } }
                }
            };

            let hint = size_hint(ctx, input, Some(i));
            impls = quote! {
                #impls

                #[allow(non_camel_case_types)]
                impl<#args> ::core::convert::From<#var_init_ident<#args>> for #init_ident<#init_args> {
                    fn from(this: #var_init_ident<#args>) -> Self {
                        Self::#var_ident #body
                    }
                }

                #[allow(non_camel_case_types)]
                unsafe impl #all_params ::flatty::Emplacer<#self_ident #self_args> for #var_init_ident<#args>
                #where_clause
                {
                    #hint
                    unsafe fn emplace_unchecked<'__flatty_a>(
                        self,
                        __flatty_bytes: &'__flatty_a mut [::core::mem::MaybeUninit<::core::primitive::u8>],
                    ) -> ::core::result::Result<&'__flatty_a mut #self_ident #self_args, ::flatty::Error> {
                        unsafe {
                            <#init_ident<#init_args> as ::flatty::Emplacer<#self_ident #self_args>>::emplace_unchecked(
                                ::core::convert::Into::into(self),
                                __flatty_bytes,
                            )
                        }
                    }
                }
            }
        }
    }

    let len = if ctx.info.sized {
        // Do not touch the next frame when given a longer destination.
        quote! { ::core::mem::size_of::<#self_ident #self_args>() }
    } else {
        quote! {
            ::flatty::utils::floor_mul(
                <[_]>::len(__flatty_bytes),
                <#self_ident #self_args as ::flatty::traits::FlatLayout>::ALIGN,
            )
        }
    };
    let (type_params, _, _) = input.generics.split_for_impl();
    let field_bounds = init_params.iter().flatten().map(|param| &param.bound);
    let init_args = make_args(init_params.iter().flatten());
    let all_params = extend_params(&input.generics, init_params.iter().flatten());
    // A unit variant or a short payload may leave any amount of unused space.
    // AsBytes exposes the complete storage as initialized bytes. In a DST
    // struct the AsBytes field bounds rule out gaps between fields.
    let initialize_storage = if ctx.info.as_bytes && ctx.stored() {
        quote! { <[_]>::fill(__flatty_bytes, ::core::mem::MaybeUninit::new(0)); }
    } else {
        quote! {}
    };
    let hint = size_hint(ctx, input, None);
    quote! {
        #impls

        // Interpret field types in the original type's scope. In particular,
        // the initializer's synthetic type parameters cannot shadow them.
        impl #type_params #self_ident #self_args #where_clause {
            unsafe fn __flatty_init(
                __flatty_init: #init_ident<#(impl #field_bounds,)*>,
                __flatty_bytes: &mut [::core::mem::MaybeUninit<::core::primitive::u8>],
            ) -> ::core::result::Result<(), ::flatty::Error> {
                #initialize_storage
                #body
                ::core::result::Result::Ok(())
            }
        }

        #[allow(non_camel_case_types)]
        unsafe impl #all_params ::flatty::Emplacer<#self_ident #self_args> for #init_ident<#init_args>
        #where_clause
        {
            #hint
            unsafe fn emplace_unchecked<'__flatty_a>(
                self,
                __flatty_bytes: &'__flatty_a mut [::core::mem::MaybeUninit<::core::primitive::u8>],
            ) -> ::core::result::Result<&'__flatty_a mut #self_ident #self_args, ::flatty::Error> {
                let len = #len;
                let __flatty_bytes = &mut __flatty_bytes[..len];
                unsafe { <#self_ident #self_args>::__flatty_init(self, __flatty_bytes)? };
                ::core::result::Result::Ok(unsafe {
                    <#self_ident #self_args as ::flatty::traits::FlatLayout>::from_mut_uninit_bytes_unchecked(__flatty_bytes)
                })
            }
        }
    }
}

pub fn default_struct(input: &DeriveInput) -> TokenStream {
    let vis = in_child(&input.vis);
    quote! {
        /// Construct the default value directly in the supplied storage.
        #[derive(Clone, Copy, Default, Debug)]
        #vis struct DefaultInit;
    }
}

pub fn impl_default(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let name = &input.ident;
    let module = &ctx.module;
    let (params, args, _) = input.generics.split_for_impl();
    let (init, fields) = match &input.data {
        Data::Struct(data) => (quote!(#module::Init), &data.fields),
        Data::Enum(data) => {
            let variant = &data.variants[ctx.default_variant.unwrap()];
            let var = &variant.ident;
            (quote!(#module::init::#var), &variant.fields)
        }
        Data::Union(_) => unreachable!(),
    };

    // All variants must be flat, but only the selected variant needs defaults.
    // Keep private field types out of the public DefaultEmplacer type.
    let mut bounds = generic::where_clause(
        input,
        quote!(::flatty::Flat + ::core::marker::Sized),
        Some(quote!(::flatty::Flat)),
    );
    let values = fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let ty = &field.ty;
            let member = base::member(field, index);
            bounds.extend(quote!(#ty: ::flatty::FlatDefault,));
            quote!(#member: <#ty as ::flatty::FlatDefault>::default_emplacer())
        })
        .collect::<Vec<_>>();

    quote! {
        impl #params ::flatty::FlatDefault for #name #args #bounds {
            type DefaultEmplacer = #module::DefaultInit;
            fn default_emplacer() -> Self::DefaultEmplacer {
                #module::DefaultInit
            }
        }

        // SAFETY: Delegate to the generated initializer for the same target,
        // preserving the storage, alignment and initialization requirements.
        unsafe impl #params ::flatty::Emplacer<#name #args> for #module::DefaultInit #bounds {
            unsafe fn emplace_unchecked<'__flatty_a>(
                self,
                bytes: &'__flatty_a mut [::core::mem::MaybeUninit<::core::primitive::u8>],
            ) -> ::core::result::Result<&'__flatty_a mut #name #args, ::flatty::Error> {
                let init = #init { #(#values),* };
                unsafe { <_ as ::flatty::Emplacer<#name #args>>::emplace_unchecked(init, bytes) }
            }
        }
    }
}
