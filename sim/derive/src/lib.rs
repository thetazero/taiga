//! `#[derive(Turn)]`: see `torus.rs` in the simulation.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{Attribute, Data, DeriveInput, Expr, Fields, parse_macro_input};

/// Turns every field, except for those that are `#[still]`. Nothing in a type that's `#[still]` is turned.
#[proc_macro_derive(Turn, attributes(still, squares))]
pub fn turn(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let turned = match &input.data {
        _ if is_still(&input.attrs) => Ok(quote!()),
        Data::Struct(data) => turn_fields(&data.fields).map(|(pattern, turned)| {
            quote! {
                let Self #pattern = self;
                #turned
            }
        }),
        Data::Enum(data) => {
            let arms = data.variants.iter().map(|v| {
                let variant = &v.ident;
                let (pattern, turned) = turn_fields(&v.fields)?;
                Ok(quote!(Self::#variant #pattern => { #turned }))
            });
            arms.collect::<syn::Result<Vec<_>>>().map(|arms| quote!(match self { #(#arms)* }))
        }
        Data::Union(_) => Err(syn::Error::new_spanned(name, "unions can't be turned")),
    };
    let turned = turned.unwrap_or_else(|e| e.to_compile_error());
    let (generics, arguments, bounds) = input.generics.split_for_impl();
    quote! {
        impl #generics crate::torus::Turn for #name #arguments #bounds {
            #[allow(unused_variables)]
            fn turn(&mut self, window: crate::torus::Window) {
                #turned
            }
        }
    }
    .into()
}

fn is_still(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("still"))
}

/// A pattern that takes the fields apart, and what turns them.
fn turn_fields(fields: &Fields) -> syn::Result<(proc_macro2::TokenStream, proc_macro2::TokenStream)> {
    let mut patterns = Vec::new();
    let mut turned = Vec::new();
    for (i, (member, field)) in fields.members().zip(fields).enumerate() {
        if is_still(&field.attrs) {
            continue;
        }
        let bound = format_ident!("field_{i}");
        patterns.push(quote!(#member: #bound));
        let squares = field.attrs.iter().find(|a| a.path().is_ident("squares"));
        turned.push(match squares {
            Some(width) => {
                let width: Expr = width.parse_args()?;
                quote!(crate::torus::Squares::turn_squares(#bound, #width, window);)
            }
            None => quote!(crate::torus::Turn::turn(#bound, window);),
        });
    }
    Ok((quote!({ #(#patterns,)* .. }), quote!(#(#turned)*)))
}
