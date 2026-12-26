use crate::{derive_action::derive_action, test::test};
use proc_macro2::TokenStream;
use quote::quote;

fn check_runtime_path(expand: impl Fn(&TokenStream) -> TokenStream) {
    let gpui = quote!(::gpui);
    let runtime = quote!(::muxy_ui::runtime);
    let original = expand(&gpui).to_string();
    let expected = original.replace(&gpui.to_string(), &runtime.to_string());
    assert_ne!(original, expected, "expected a GPUI path in the expansion");
    assert_eq!(expand(&runtime).to_string(), expected);
}

#[test]
fn action_runtime_paths() {
    for input in [
        quote! { struct Open(String); },
        quote! { #[action(no_json)] struct Close; },
    ] {
        check_runtime_path(|path| derive_action(path, input.clone()));
    }
}

#[test]
fn test_runtime_paths() {
    for function in [
        quote! { fn sync(cx: &mut TestAppContext, app: &App, rng: StdRng) {} },
        quote! { async fn background(cx: &TestAppContext, exec: BackgroundExecutor, rng: StdRng) {} },
    ] {
        check_runtime_path(|path| {
            let expanded = test(path, quote!(), function.clone());
            let seed = quote!(#path::private::rand::SeedableRng::seed_from_u64(_seed));
            assert!(expanded.to_string().contains(&seed.to_string()));
            expanded
        });
    }
}
