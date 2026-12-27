//! The derive macros of `curiosa-plugin`, which has their documentation.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Attribute, Data, DeriveInput, Error, Expr, Fields, Ident, Lit, LitStr, Meta, Result};

/// Makes a struct the settings of a plugin. See `curiosa_plugin::Settings`.
#[proc_macro_derive(Settings, attributes(setting))]
pub fn settings(input: TokenStream) -> TokenStream {
    expand(input, settings_of)
}

/// Makes an enum a setting that is a list to pick from. See `curiosa_plugin::Settings`.
#[proc_macro_derive(Choice, attributes(choice))]
pub fn choice(input: TokenStream) -> TokenStream {
    expand(input, choice_of)
}

fn expand(input: TokenStream, make: fn(DeriveInput) -> Result<Tokens>) -> TokenStream {
    let input = syn::parse(input).and_then(make);
    input.unwrap_or_else(Error::into_compile_error).into()
}

fn settings_of(input: DeriveInput) -> Result<Tokens> {
    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => &fields.named,
            _ => return Err(Error::new_spanned(&input.ident, "the fields need names")),
        },
        _ => return Err(Error::new_spanned(&input.ident, "settings have to be a struct")),
    };
    let (mut described, mut read) = (Vec::new(), Vec::new());
    for field in fields {
        let Some(ident) = &field.ident else { continue };
        let options = Options::read(&field.attrs, "setting", &["default", "min", "max"])?;
        let ty = &field.ty;
        let id = ident.unraw().to_string();
        let name = options.name.unwrap_or_else(|| words(&id));
        let description = documentation(&field.attrs);
        let some = |value: Option<Expr>| match value {
            Some(value) => quote!(::core::option::Option::Some(#value)),
            None => quote!(::core::option::Option::None),
        };
        let [default, min, max] = [options.default, options.min, options.max].map(some);
        let limits = quote!(::curiosa_plugin::Limits { default: #default, min: #min, max: #max });
        described.push(quote!(::curiosa_plugin::Setting {
            id: #id.into(),
            name: #name.into(),
            description: #description.into(),
            kind: <#ty as ::curiosa_plugin::SettingType>::kind(#limits),
        }));
        read.push(quote!(#ident: ::curiosa_plugin::read_setting::<#ty>(#id)));
    }
    let ident = &input.ident;
    let (generics, types, conditions) = input.generics.split_for_impl();
    Ok(quote! {
        impl #generics ::curiosa_plugin::Settings for #ident #types #conditions {
            fn describe() -> ::std::vec::Vec<::curiosa_plugin::Setting> {
                ::std::vec![#(#described),*]
            }
            fn read() -> Self {
                Self { #(#read),* }
            }
        }
    })
}

fn choice_of(input: DeriveInput) -> Result<Tokens> {
    let Data::Enum(data) = &input.data else {
        return Err(Error::new_spanned(&input.ident, "a choice has to be an enum"));
    };
    let mut choices = Vec::new();
    for variant in &data.variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(Error::new_spanned(variant, "a choice can't have fields"));
        }
        let options = Options::read(&variant.attrs, "choice", &[])?;
        let ident = &variant.ident;
        let id = snake_case(&ident.unraw().to_string());
        let name = options.name.unwrap_or_else(|| words(&id));
        choices.push(quote!((Self::#ident, #id, #name)));
    }
    let ident = &input.ident;
    Ok(quote! {
        impl ::curiosa_plugin::Choice for #ident {
            const ALL: &'static [(Self, &'static str, &'static str)] = &[#(#choices),*];
        }
        impl ::curiosa_plugin::SettingType for #ident {
            fn kind(limits: ::curiosa_plugin::Limits<Self>) -> ::curiosa_plugin::SettingKind {
                ::curiosa_plugin::choice_kind(limits)
            }
            fn read(value: ::curiosa_plugin::SettingValue) -> ::core::option::Option<Self> {
                ::curiosa_plugin::read_choice(value)
            }
        }
    })
}

/// What is in `#[setting(…)]` or `#[choice(…)]`.
#[derive(Default)]
struct Options {
    name: Option<String>,
    default: Option<Expr>,
    min: Option<Expr>,
    max: Option<Expr>,
}

impl Options {
    /// Every one can have a `name`, and also what is `allowed`.
    fn read(attributes: &[Attribute], attribute: &str, allowed: &[&str]) -> Result<Self> {
        let mut options = Self::default();
        for attribute in attributes.iter().filter(|a| a.path().is_ident(attribute)) {
            attribute.parse_nested_meta(|meta| {
                let key = meta.path.get_ident().map(Ident::to_string).unwrap_or_default();
                if key == "name" {
                    options.name = Some(meta.value()?.parse::<LitStr>()?.value());
                    return Ok(());
                }
                let place = match key.as_str() {
                    _ if !allowed.contains(&key.as_str()) => {
                        let known = ["name"].iter().chain(allowed).copied().collect::<Vec<_>>();
                        return Err(meta.error(format!("only takes {}", known.join(", "))));
                    }
                    "default" => &mut options.default,
                    "min" => &mut options.min,
                    _ => &mut options.max,
                };
                *place = Some(meta.value()?.parse()?);
                Ok(())
            })?;
        }
        Ok(options)
    }
}

/// The documentation comment, with one line per paragraph.
fn documentation(attributes: &[Attribute]) -> String {
    let mut text = String::new();
    for attribute in attributes.iter().filter(|attribute| attribute.path().is_ident("doc")) {
        let Meta::NameValue(meta) = &attribute.meta else { continue };
        let Expr::Lit(value) = &meta.value else { continue };
        let Lit::Str(line) = &value.lit else { continue };
        match line.value().trim() {
            "" => text.push('\n'),
            line => {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push(' ');
                }
                text += line;
            }
        }
    }
    text.trim().to_owned()
}

/// `hide_watched` as `Hide watched`.
fn words(id: &str) -> String {
    let words = id.replace('_', " ");
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// `MostViewed` as `most_viewed`.
fn snake_case(name: &str) -> String {
    let mut id = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !id.is_empty() {
            id.push('_');
        }
        id.extend(letter.to_lowercase());
    }
    id
}
