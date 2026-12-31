use crate::Context;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput};

/// Use the union only to select the largest payload size, including for
/// generic enums. Every Wire field is byte-aligned and padding-free, so a
/// largest variant covers the entire union. MaybeUninit preserves all these
/// bytes on moves without requiring any particular variant to be valid.
pub fn struct_(ctx: &Context, input: &DeriveInput) -> (TokenStream, TokenStream) {
    let Data::Enum(data) = &input.data else { unreachable!() };
    let attrs = &input.attrs;
    let vis = &input.vis;
    let ident = &input.ident;
    let params = &input.generics.params;
    let where_clause = &input.generics.where_clause;
    let module = &ctx.module;
    let tag = quote!(#module::Tag);

    // Keep user field types in the declaring module so their paths and
    // generic arguments resolve in the same scope as the original enum.
    let mut layouts = TokenStream::new();
    let mut payloads = Vec::new();
    let mut variants = Vec::new();
    let mut members = Vec::new();
    for (i, variant) in data.variants.iter().enumerate() {
        variants.push(format_ident!("V{i}"));
        members.push(format_ident!("v{i}"));
        if variant.fields.is_empty() {
            payloads.push(quote! { () });
            continue;
        }
        let layout = format_ident!("Variant{i}");
        let fields: Vec<_> = (0..variant.fields.len()).map(|j| format_ident!("F{j}")).collect();
        let types = variant.fields.iter().map(|field| &field.ty);
        layouts.extend(quote! {
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub(in super::super) struct #layout<#(#fields),*>(#(#fields),*);
        });
        payloads.push(quote! { #module::storage::#layout<#(#types),*> });
    }

    // The parent can replace the wrapper's storage as a whole, but must
    // never be able to swap just the tag or payload in safe code.
    let storage = quote! {
        #[allow(dead_code)]
        pub(super) mod storage {
            use ::core::{mem::{size_of, ManuallyDrop, MaybeUninit}, primitive::u8, slice};

            #layouts

            #[repr(C)]
            #[derive(Clone, Copy)]
            pub(in super::super) union Payload<#(#variants),*> {
                #(#members: ManuallyDrop<#variants>,)*
            }

            #[repr(C)]
            #[derive(Copy)]
            pub(in super::super) struct Storage<Tag, Data> {
                tag: Tag,
                data: MaybeUninit<Data>,
            }

            impl<Tag: Copy, Data> Clone for Storage<Tag, Data> {
                fn clone(&self) -> Self {
                    // SAFETY: Tag is Copy and MaybeUninit has no drop obligations.
                    // Copy the entire representation, including reserved bytes.
                    unsafe { ::core::ptr::read(self) }
                }
            }

            impl<Tag: Copy, Data> Storage<Tag, Data> {
                pub(in super::super) fn tag(&self) -> Tag {
                    self.tag
                }

                pub(in super::super) fn data(&self) -> &[MaybeUninit<u8>] {
                    unsafe { slice::from_raw_parts(self.data.as_ptr().cast(), size_of::<Data>()) }
                }

                pub(in super::super) unsafe fn data_mut(&mut self) -> &mut [MaybeUninit<u8>] {
                    unsafe { slice::from_raw_parts_mut(self.data.as_mut_ptr().cast(), size_of::<Data>()) }
                }
            }
        }
    };
    let definition = quote! {
        #(#attrs)*
        #[repr(transparent)]
        #vis struct #ident<#params> #where_clause {
            storage: #module::storage::Storage<#tag, #module::storage::Payload<#(#payloads),*>>,
        }
    };
    (definition, storage)
}
