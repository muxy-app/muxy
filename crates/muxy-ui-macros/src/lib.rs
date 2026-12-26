mod derive_action;
mod register_action;
#[cfg(test)]
mod runtime_path;
mod test;

use proc_macro::TokenStream;
use quote::quote;

#[proc_macro_attribute]
pub fn test(args: TokenStream, function: TokenStream) -> TokenStream {
    test::test(&quote!(::muxy_ui::runtime), args.into(), function.into()).into()
}

#[proc_macro_derive(Action, attributes(action))]
pub fn derive_action(input: TokenStream) -> TokenStream {
    derive_action::derive_action(&quote!(::muxy_ui::runtime), input.into()).into()
}
