use std::path::PathBuf;

use muxy_app_core::session_link::SessionLink;
use rune::App;
use url::Url;

use crate::desktop::{Desktop, dispatch};
use crate::state::messages::Msg;

fn folder(value: &str) -> Option<PathBuf> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    Some(url.to_file_path().ok()?.components().collect())
}

pub(crate) fn opened(urls: &[String]) -> Msg {
    if let Some(link) = urls.iter().rev().find(|v| v.starts_with("muxy://pair?")) {
        return Msg::Remote(crate::state::remotes::Action::Pair(link.clone()));
    }
    let link = urls.iter().rev().find_map(|s| SessionLink::parse(s));
    Msg::Open(link, urls.iter().filter_map(|s| folder(s)).collect())
}

pub(crate) fn install(app: App<Desktop>) -> App<Desktop> {
    if !cfg!(target_os = "macos") && !rune::is_headless() {
        return app.on_open_args(|d, _, tx| dispatch(d, Msg::Open(None, Vec::new()), tx));
    }
    app.on_open_url(|d, url, tx| dispatch(d, opened(&[url.to_owned()]), tx))
        .on_open_files(|d, paths, tx| dispatch(d, Msg::Open(None, paths.to_vec()), tx))
        .on_open_args(|d, args, tx| {
            let folders = args
                .args
                .iter()
                .map(|arg| {
                    args.cwd
                        .as_ref()
                        .map_or_else(|| PathBuf::from(arg), |dir| dir.join(arg))
                })
                .collect();
            dispatch(d, Msg::Open(None, folders), tx);
        })
}

pub(crate) fn claim() -> Result<bool, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    muxy_core::dirs::muxy_dir()
        .map_err(|e| e.to_string())?
        .hash(&mut hash);
    let id = muxy_core::release::Channel::current().bundle_identifier();
    Ok(rune::single_instance(&format!("{id}.{:x}", hash.finish())))
}
