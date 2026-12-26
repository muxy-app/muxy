use syn::ext::IdentExt;
use syn::{Ident, Item, Type, UseTree, Visibility};

const REPLACED: &str = "
    div Div Stateful Styled ParentElement InteractiveElement StatefulInteractiveElement prelude Empty
    DispatchPhase Rgba
    canvas Canvas PathBuilder Path fill outline BorderStyle BoxShadow linear_gradient
    linear_color_stop ContentMask
    img Img StyledImage ObjectFit svg
    list ListState ListAlignment ListOffset ScrollHandle
    deferred anchored Anchor
    Animation AnimationExt ease_out_quint
    Element GlobalElementId InspectorElementId LayoutId AvailableSpace Hitbox HitboxBehavior
    font Font FontId FontFallbacks FontFeatures FontStyle GlyphId ShapedGlyphs TextRun LineLayout
    WrappedLine WrappedLineLayout AppleTextSystem
    EntityInputHandler ElementInputHandler UTF16Selection
";

#[test]
fn runtime_does_not_expose_rendering_crate_roots_or_globs() {
    let runtime = syn::parse_file(include_str!("../src/runtime.rs")).expect("parse runtime");
    if let Some(name) = runtime.items.iter().find_map(forbidden_item) {
        panic!("runtime must not re-export {name}");
    }
}

fn forbidden_item(item: &Item) -> Option<String> {
    match item {
        Item::Use(export) if matches!(export.vis, Visibility::Public(_)) => {
            forbidden_export(&export.tree, None)
        }
        Item::ExternCrate(export) if matches!(export.vis, Visibility::Public(_)) => {
            forbidden_name(&export.ident)
        }
        Item::Mod(module) if matches!(module.vis, Visibility::Public(_)) => {
            let (_, items) = module.content.as_ref()?;
            items.iter().find_map(forbidden_item)
        }
        Item::Type(alias) if matches!(alias.vis, Visibility::Public(_)) => {
            forbidden_name(&alias.ident).or_else(|| forbidden_type(&alias.ty))
        }
        _ => None,
    }
}

fn forbidden_type(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(path) => forbidden_name(&path.path.segments.last()?.ident),
        Type::Paren(paren) => forbidden_type(&paren.elem),
        Type::Group(group) => forbidden_type(&group.elem),
        _ => None,
    }
}

fn forbidden_name(ident: &Ident) -> Option<String> {
    let name = ident.unraw().to_string();
    (matches!(name.as_str(), "gpui" | "gpui_platform")
        || name.starts_with("gpui_platform_")
        || REPLACED.split_whitespace().any(|word| name == word))
    .then_some(name)
}

fn forbidden_export(tree: &UseTree, parent: Option<&Ident>) -> Option<String> {
    let check = |name: &Ident| {
        forbidden_name(if name == "self" {
            parent.unwrap_or(name)
        } else {
            name
        })
    };
    match tree {
        UseTree::Path(path) => forbidden_export(&path.tree, Some(&path.ident)),
        UseTree::Name(name) => check(&name.ident),
        UseTree::Rename(alias) => check(&alias.ident).or_else(|| forbidden_name(&alias.rename)),
        UseTree::Glob(_) => Some("*".to_owned()),
        UseTree::Group(group) => group
            .items
            .iter()
            .find_map(|item| forbidden_export(item, parent)),
    }
}
