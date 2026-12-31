mod analysis;
mod context;
mod info;
mod items;
mod utils;

use context::{Context, EnumRepr};
use info::Info;

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput, Error};

/// Attribute macro that creates a flat type from `struct` or `enum` declaration.
///
/// A type named `Packet` gets a `packet` module with the same visibility.
/// Each field of `packet::Init` accepts its own emplacer. Sized types support
/// `FlatLayout::from_init`. Enums also provide `packet::init::Variant` for
/// each variant and implement `FlatEnum` with `tag()`, `view()` and `view_mut()`.
/// Use `packet::Tag`, `packet::Ref` and `packet::Mut` to match their results.
/// Flat types cannot implement `Drop`. Unsized enums support `Debug`, `PartialEq`,
/// `Eq`, `Hash`, `PartialOrd` and `Ord` derives through the active variant's view.
///
/// # Usage examples
///
/// ```rust_no_check
/// #[flatty::flat(sized = false)]
/// struct ... { ... }
/// ```
///
/// or
///
/// ```rust_no_check
/// #[flatty::flat(sized = false, tag_type = "u32")]
/// enum ... { ... }
/// ```
///
/// # Arguments
///
/// + `module = "name"` overrides the default snake_case helper module name.
/// + `sized: bool`, optional, `true` by default. Whether structure is sized or not.
/// + `tag_type: str`, for `enum` declaration only, optional, `"u8"` by default.
///   The type used for enum variant index. Possible values: `"u8"`, `"u16"`, `"u32"`.
/// + `default = true` implements `Default` for sized types and `FlatDefault`
///   with a named `packet::DefaultInit` emplacer for unsized types. On an enum
///   mark one variant with `#[default]`. Only its fields need defaults.
///
/// The following flags default to `false` and can be combined.
///
/// + `as_bytes = true` implements `AsBytes`. All fields must implement `AsBytes`.
///   Sized structs must have no padding. For native sized enums each variant
///   must fill the whole representation. Use `wire = true` for generic payloads.
///   Generic and dynamically sized structs with multiple fields require
///   `Unaligned` fields to rule out gaps.
/// + `unaligned = true` implements `Unaligned`, requiring byte-aligned fields and a `u8` tag.
/// + `portable = true` implements `Portable`, requiring platform-independent fields and a
///   `u8` tag. The representation may contain padding or inactive payload bytes.
/// + `wire = true` enables all three properties. Sized enums keep native
///   variants when the declared field types and counts match across variants,
///   ignoring field names and order. This includes single-variant and fieldless
///   enums. Other sized wire enums use private storage for the largest
///   variant and initialize spare bytes to zero.
#[proc_macro_attribute]
pub fn flat(attr: TokenStream, item: TokenStream) -> TokenStream {
    let info = parse_macro_input!(attr as Info);
    let input = parse_macro_input!(item as DeriveInput);
    analysis::analyze(info, input)
        .map(generate)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn generate(
    analysis::Analysis {
        ctx,
        input,
        derives,
        field_pattern,
    }: analysis::Analysis,
) -> proc_macro2::TokenStream {
    let payload_enum = ctx.enum_repr.is_some() && !ctx.fieldless();
    let proof = field_pattern.map(|pattern| {
        let ident = &input.ident;
        let (params, args, bounds) = input.generics.split_for_impl();
        quote! {
            impl #params #ident #args #bounds {
                #[allow(dead_code)]
                fn __flatty_check_fields(&self) {
                    let (#pattern) = self;
                }
            }
        }
    });
    let derive_default = (ctx.info.sized && ctx.info.default && !payload_enum).then(|| quote!(#[derive(Default)]));
    let (definition, storage) = match ctx.enum_repr {
        None => (quote! { #derive_default #[repr(C)] #input }, quote! {}),
        Some(EnumRepr::Stored) if ctx.info.sized => items::sized_enum::struct_(&ctx, &input),
        Some(EnumRepr::Stored) => items::unsized_enum::struct_(&ctx, &input),
        Some(_) => {
            let tag = ctx.info.tag_type.as_ref().unwrap();
            let repr = if ctx.fieldless() { quote!(#tag) } else { quote!(C, #tag) };
            (quote! { #derive_default #[repr(#repr)] #input }, quote! {})
        }
    };
    let module = &ctx.module;
    let vis = &input.vis;
    let enum_items = ctx.enum_repr.map(|_| {
        let tag = items::tag::struct_(&ctx, &input);
        let views = items::enum_::views(&ctx, &input, &derives);
        quote! { #tag #views }
    });
    let enum_impl = ctx.enum_repr.map(|_| items::enum_::impl_(&ctx, &input));
    let init_struct = items::init::struct_(&input);
    let default_struct = (!ctx.info.sized && ctx.info.default).then(|| items::init::default_struct(&input));
    let init_impl = items::init::impl_(&ctx, &input);
    let enum_traits = payload_enum.then(|| items::enum_traits::impls(&ctx, &input, &derives));
    let unsized_layout = (!ctx.info.sized).then(|| {
        let align = items::align_as::struct_(&ctx, &input);
        let base = items::base::impl_(&ctx, &input);
        let default = ctx.info.default.then(|| items::init::impl_default(&ctx, &input));
        // The layout helper may contain private field types. Keep those
        // inside its definition, outside the public associated type arguments.
        quote! {
            const _: () = { #align #base };
            #default
        }
    });
    let base_self_impl = items::base::self_impl(&ctx, &input);
    let cast_impl = items::cast::impl_(&ctx, &input);
    let flat_impl = items::flat::impl_(&ctx, &input);
    let marker_impls = items::markers::impls(&ctx, &input);
    quote! {
        #definition
        #proof
        #vis mod #module {
            #storage
            #enum_items
            #init_struct
            #default_struct
        }
        #enum_impl
        #init_impl
        #enum_traits
        #unsized_layout
        #base_self_impl
        #cast_impl
        #flat_impl
        #marker_impls
    }
}

/// Derive `flatty_repr::WireRepr` using each field's own representation.
///
/// The generated companion is named `Wire` followed by the type name.
/// Use `#[wire(name = "Packet")]` to override it. Use `#[wire(identity)]`
/// on an existing sized `Wire` type to make it its own representation.
#[proc_macro_derive(WireRepr, attributes(wire))]
pub fn wire_repr(item: TokenStream) -> TokenStream {
    items::wire_repr::generate(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(Error::into_compile_error)
        .into()
}
