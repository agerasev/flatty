use crate::{items::base, utils::generic, Context};
use convert_case::{Case, Casing};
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

fn variant_ident(init_ident: &Ident, var_ident: &Ident) -> Ident {
    format_ident!("{}{}", init_ident, var_ident)
}

pub fn struct_(ctx: &Context, input: &DeriveInput) -> TokenStream {
    fn collect_fields(fields: &Fields, prefix: &str, pub_: bool) -> (TokenStream, TokenStream) {
        let get_vis = |param: &Param| {
            if pub_ {
                quote! { pub }
            } else {
                let vis = &param.field.vis;
                quote! { #vis }
            }
        };
        let params = fields_params(fields, prefix);
        match fields {
            Fields::Unit => (quote! {}, quote! {;}),
            Fields::Unnamed(..) => {
                let items = params.iter().fold(quote! {}, |accum, param| {
                    let ty = &param.ident;
                    let vis = get_vis(param);
                    quote! { #accum #vis #ty, }
                });
                (quote! { ( #items ) }, quote! {;})
            }
            Fields::Named(..) => {
                let items = params.iter().fold(quote! {}, |accum, param| {
                    let ty = &param.ident;
                    let fi = param.field.ident.as_ref().unwrap();
                    let vis = get_vis(param);
                    quote! { #accum #vis #fi: #ty, }
                });
                (quote! { { #items } }, quote! {})
            }
        }
    }

    let init_ident = &ctx.idents.init;
    let vis = &input.vis;

    let prefix = "";
    let params = data_params(&input.data, prefix);
    match &input.data {
        Data::Struct(data) => {
            let args = make_args(params.iter().flatten());
            let (body, semi) = collect_fields(&data.fields, prefix, false);
            quote! {
                #[allow(non_camel_case_types)]
                #vis struct #init_ident<#args> #body #semi
            }
        }
        Data::Enum(data) => {
            let mut items = quote! {};
            let mut variants = quote! {};
            let mut namespace_items = quote! {};
            for (index, var) in data.variants.iter().enumerate() {
                let var_ident = &var.ident;
                let prefix = format!("{prefix}__{index}");
                let (var_body, _) = collect_fields(&var.fields, &prefix, false);
                variants = quote! {
                    #variants
                    #var_ident #var_body,
                };

                let var_init_ident = variant_ident(init_ident, var_ident);
                namespace_items = quote! {
                    #namespace_items
                    #var_init_ident as #var_ident,
                };

                let var_args = make_args(fields_params(&var.fields, "").iter());
                let (body, semi) = collect_fields(&var.fields, "", true);
                items = quote! {
                    #items

                    #[allow(non_camel_case_types)]
                    #vis struct #var_init_ident<#var_args> #body #semi
                }
            }

            let args = make_args(params.iter().flatten());

            let namespace_name = Ident::new(&init_ident.to_string().as_str().to_case(Case::Snake), init_ident.span());
            let namespace = if let Visibility::Inherited = vis {
                quote! {}
            } else {
                // A restricted visibility is relative to the declaring module.
                // Re-exporting from its child adds one more level of `super`.
                let export = match vis {
                    Visibility::Restricted(r) if r.path.is_ident("self") => quote!(pub(super)),
                    Visibility::Restricted(r) if r.path.segments[0].ident == "super" => {
                        let path = &r.path;
                        quote!(pub(in super::#path))
                    }
                    _ => quote!(#vis),
                };
                quote! {
                    #[allow(unused_imports)]
                    #vis mod #namespace_name {
                        #export use super::{
                            #namespace_items
                        };
                    }
                }
            };

            quote! {
                #namespace

                #[allow(non_camel_case_types)]
                #vis enum #init_ident<#args> { #variants }

                #items
            }
        }
        _ => unimplemented!(),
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
    let init_ident = &ctx.idents.init;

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
            let tag_ident = &ctx.idents.tag;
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
            let var_init_ident = variant_ident(init_ident, var_ident);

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

pub fn constructor(input: &DeriveInput) -> TokenStream {
    let name = &input.ident;
    let (params, args, bounds) = input.generics.split_for_impl();
    quote! {
        impl #params #name #args #bounds {
            /// Construct a sized flat value from an initializer.
            pub fn new(init: impl ::flatty::Emplacer<Self>) -> ::core::result::Result<Self, ::flatty::Error>
            where Self: ::flatty::Flat
            {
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
    }
}

pub fn impl_default(ctx: &Context, input: &DeriveInput) -> TokenStream {
    let self_ident = &input.ident;
    let init_ident = &ctx.idents.init;

    let (self_params, self_args, where_clause) = input.generics.split_for_impl();

    let (ty, body) = match &input.data {
        Data::Struct(data) => {
            let args = data.fields.iter().fold(quote! {}, |a, f| {
                let ty = &f.ty;
                quote! { #a <#ty as ::flatty::FlatDefault>::DefaultEmplacer, }
            });
            let body = match &data.fields {
                Fields::Unit => quote! {},
                Fields::Unnamed(..) => {
                    let items = data.fields.iter().fold(quote! {}, |a, f| {
                        let ty = &f.ty;
                        quote! { #a <#ty as ::flatty::FlatDefault>::default_emplacer(), }
                    });
                    quote! { (#items) }
                }
                Fields::Named(..) => {
                    let items = data.fields.iter().fold(quote! {}, |a, f| {
                        let ident = f.ident.as_ref().unwrap();
                        let ty = &f.ty;
                        quote! { #a #ident: <#ty as ::flatty::FlatDefault>::default_emplacer(), }
                    });
                    quote! { { #items } }
                }
            };
            (quote! { #init_ident<#args> }, quote! { #init_ident #body })
        }
        Data::Enum(data) => {
            let default_variant = &data.variants[ctx.default_variant.unwrap()];
            let ty = variant_ident(init_ident, &default_variant.ident);
            let ty_args = default_variant.fields.iter().fold(quote! {}, |a, f| {
                let ty = &f.ty;
                quote! { #a <#ty as ::flatty::FlatDefault>::DefaultEmplacer, }
            });
            let body = match &default_variant.fields {
                Fields::Unit => quote! { #ty },
                Fields::Unnamed(..) => {
                    let items = default_variant.fields.iter().fold(quote! {}, |a, f| {
                        let ty = &f.ty;
                        quote! { #a <#ty as ::flatty::FlatDefault>::default_emplacer(), }
                    });
                    quote! { #ty(#items) }
                }
                Fields::Named(..) => {
                    let items = default_variant.fields.iter().fold(quote! {}, |a, f| {
                        let ident = f.ident.as_ref().unwrap();
                        let ty = &f.ty;
                        quote! { #a #ident: <#ty as ::flatty::FlatDefault>::default_emplacer(), }
                    });
                    quote! { #ty { #items } }
                }
            };
            (quote! { #ty<#ty_args> }, body)
        }
        _ => unimplemented!(),
    };

    quote! {
        impl #self_params ::flatty::FlatDefault for #self_ident #self_args
        #where_clause
        {
            type DefaultEmplacer = #ty;
            fn default_emplacer() -> Self::DefaultEmplacer {
                #body
            }
        }
    }
}
