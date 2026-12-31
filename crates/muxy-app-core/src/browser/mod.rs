pub mod api;
pub mod automation;
mod target;

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::{AppError, AppState, Direction, Pane, PaneContent, PaneId, ProjectId, Tab, TabId};

pub use target::resolve_target;

pub const BLANK: &str = "about:blank";
pub const MIN_ZOOM: f64 = 0.5;
pub const MAX_ZOOM: f64 = 3.0;
const ZOOM_STEP: f64 = 1.1;
const AUTHORITY_END: &[char] = if cfg!(target_os = "macos") {
    &['/', '?', '#']
} else {
    &['/', '?', '#', '\\']
};

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrowserPane {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

impl BrowserPane {
    pub fn new(url: Option<String>, profile: Option<String>) -> Self {
        Self {
            url: url.filter(|url| !is_blank(url)),
            profile,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Brave,
    Startpage,
}

impl SearchEngine {
    pub const ALL: [Self; 5] = [
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Brave,
        Self::Startpage,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Brave => "Brave Search",
            Self::Startpage => "Startpage",
        }
    }

    const fn endpoint(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/search",
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Bing => "https://www.bing.com/search",
            Self::Brave => "https://search.brave.com/search",
            Self::Startpage => "https://www.startpage.com/sp/search",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        format!("{}?q={}", self.endpoint(), encode_query(query))
    }
}

pub fn is_blank(url: &str) -> bool {
    url.is_empty() || url == BLANK
}

pub fn resolve_input(input: &str, engine: SearchEngine) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    resolve_address(input).or_else(|| Some(engine.search_url(input)))
}

pub fn resolve_address(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    if let Some((scheme, rest)) = input.split_once(':') {
        match scheme.to_ascii_lowercase().as_str() {
            "about" => return Some(input.into()),
            "http" | "https" if rest.starts_with("//") && rest.len() > 2 => {
                return Some(input.into());
            }
            _ => {}
        }
    }
    let host = host_of(input)?;
    let scheme = if is_local_host(host) { "http" } else { "https" };
    Some(format!("{scheme}://{input}"))
}

fn host_of(input: &str) -> Option<&str> {
    let host = input
        .split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())?;
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(host, |(name, _)| name);
    let dotted = name.contains('.') && !name.starts_with('.') && !name.ends_with('.');
    let valid = name
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '.' | '-' | '_'));
    (valid && (dotted || name.eq_ignore_ascii_case("localhost"))).then_some(name)
}

fn is_local_host(host: &str) -> bool {
    is_loopback(host)
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_private())
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.to_ascii_lowercase().ends_with(".localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebAddress<'a> {
    pub host: &'a str,
    pub port: &'a str,
    pub rest: &'a str,
    pub insecure: bool,
}

pub fn web_address(url: &str) -> Option<WebAddress<'_>> {
    let (scheme, after) = url.split_once("://")?;
    let plain = scheme.eq_ignore_ascii_case("http");
    if !plain && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (authority, rest) = after.split_at(after.find(AUTHORITY_END).unwrap_or(after.len()));
    let site = authority
        .rsplit_once('@')
        .map_or(authority, |(_, site)| site);
    let host = url_host(url)?;
    Some(WebAddress {
        host,
        port: site.strip_prefix(host)?,
        rest: if rest == "/" { "" } else { rest },
        insecure: plain && !is_loopback(host),
    })
}

pub fn engine_loads(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "about", "data", "blob"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}

pub fn url_host(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(AUTHORITY_END).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(host, |(host, _)| host);
    (!host.is_empty()).then_some(host)
}

pub fn display_title<'a>(title: &'a str, url: Option<&'a str>) -> Option<&'a str> {
    let title = title.trim();
    if !title.is_empty() {
        return Some(title);
    }
    url.filter(|url| !is_blank(url)).and_then(url_host)
}

pub fn zoom_in(zoom: f64) -> f64 {
    (zoom * ZOOM_STEP).min(MAX_ZOOM)
}

pub fn zoom_out(zoom: f64) -> f64 {
    (zoom / ZOOM_STEP).max(MIN_ZOOM)
}

fn encode_query(query: &str) -> String {
    let mut encoded = String::with_capacity(query.len());
    for byte in query.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

impl AppState {
    pub fn open_browser(
        &mut self,
        project: ProjectId,
        browser: BrowserPane,
        select: bool,
    ) -> Result<(TabId, PaneId), AppError> {
        let tab = Tab::with_content(PaneContent::Browser(browser), "New Tab");
        let id = tab.id;
        let pane = tab.panes[0].id;
        let near = self.window.selected_tab.get(&project).copied();
        self.add_tab(project, tab, near)?;
        if select {
            self.select_project(project)?;
            self.select_tab(project, id)?;
        } else {
            self.window.selected_tab.entry(project).or_insert(id);
            if self.window.current_project == Some(project) && self.window.active_pane.is_none() {
                self.focus_selected_tab();
            }
            self.sync_groups(project);
        }
        Ok((id, pane))
    }

    pub fn split_browser(
        &mut self,
        pane: PaneId,
        browser: BrowserPane,
        focus: bool,
    ) -> Result<PaneId, AppError> {
        let tab = self.pane_tab_mut(pane)?;
        if tab.floating() {
            return Err(crate::tab_windows::only_terminals_float());
        }
        let new = Pane {
            id: PaneId::new(),
            title: "New Tab".into(),
            content: PaneContent::Browser(browser),
            proxy: false,
            failure: None,
        };
        tab.layout.split(pane, new.id, Direction::Right);
        let id = new.id;
        tab.zoomed = None;
        tab.panes.push(new);
        if focus {
            self.focus_pane(id)?;
        }
        Ok(id)
    }

    pub fn browser(&self, pane: PaneId) -> Option<&BrowserPane> {
        self.pane(pane).and_then(|pane| match &pane.content {
            PaneContent::Browser(browser) => Some(browser),
            _ => None,
        })
    }

    pub fn browser_pane(&self, id: &str) -> Option<PaneId> {
        if let Some(pane) = id.parse().ok().filter(|pane| self.browser(*pane).is_some()) {
            return Some(pane);
        }
        let tab: TabId = id.parse().ok()?;
        let tab = self
            .projects()
            .iter()
            .flat_map(|project| &project.tabs)
            .find(|candidate| candidate.id == tab)?;
        let is_browser = |pane: &PaneId| self.browser(*pane).is_some();
        self.shown_pane(tab)
            .filter(is_browser)
            .or_else(|| tab.layout.leaves().into_iter().find(is_browser))
    }

    pub fn set_browser_url(&mut self, pane: PaneId, url: Option<String>) -> Result<bool, AppError> {
        let browser = self.browser_mut(pane)?;
        let url = url.filter(|url| !is_blank(url));
        let changed = browser.url != url;
        browser.url = url;
        Ok(changed)
    }

    pub fn set_browser_profile(
        &mut self,
        pane: PaneId,
        profile: Option<String>,
    ) -> Result<bool, AppError> {
        let browser = self.browser_mut(pane)?;
        let changed = browser.profile != profile;
        browser.profile = profile;
        Ok(changed)
    }

    fn browser_mut(&mut self, pane: PaneId) -> Result<&mut BrowserPane, AppError> {
        match &mut self.pane_mut(pane)?.content {
            PaneContent::Browser(browser) => Ok(browser),
            _ => Err(AppError::InvalidState("pane is not a browser".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(input: &str) -> Option<String> {
        resolve_input(input, SearchEngine::Google)
    }

    #[test]
    fn typed_text_becomes_an_address_or_a_search() {
        assert_eq!(
            resolve("https://example.com/a?b=c").as_deref(),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(
            resolve("http://example.com").as_deref(),
            Some("http://example.com")
        );
        assert_eq!(
            resolve("example.com/docs").as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(
            resolve("localhost:3000/app").as_deref(),
            Some("http://localhost:3000/app")
        );
        assert_eq!(
            resolve("127.0.0.1:8080").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert_eq!(resolve("about:blank").as_deref(), Some("about:blank"));
        assert_eq!(
            resolve("rust lifetimes").as_deref(),
            Some("https://www.google.com/search?q=rust+lifetimes")
        );
        assert_eq!(
            resolve("muxy").as_deref(),
            Some("https://www.google.com/search?q=muxy")
        );
        assert_eq!(resolve("   "), None);
    }

    #[test]
    fn unsafe_schemes_become_searches() {
        for input in [
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
            "vbscript:x",
        ] {
            assert!(
                resolve(input)
                    .is_some_and(|url| url.starts_with("https://www.google.com/search?q=")),
                "{input}"
            );
        }
    }

    #[test]
    fn searches_use_the_chosen_engine_and_encode_the_query() {
        assert_eq!(
            SearchEngine::DuckDuckGo.search_url("a&b=c ü"),
            "https://duckduckgo.com/?q=a%26b%3Dc+%C3%BC"
        );
        assert_eq!(
            resolve_input("cats", SearchEngine::Brave).as_deref(),
            Some("https://search.brave.com/search?q=cats")
        );
    }

    #[test]
    fn an_address_names_the_site_it_is_on_and_marks_unencrypted_pages() {
        let address =
            |url| web_address(url).map(|address| (address.host, address.port, address.insecure));
        assert_eq!(
            address("https://bank.example@evil.example/login"),
            Some(("evil.example", "", false))
        );
        assert_eq!(
            address("http://bank.example:8080/a@b"),
            Some(("bank.example", ":8080", true))
        );
        assert_eq!(
            address("http://192.168.1.4/"),
            Some(("192.168.1.4", "", true))
        );
        assert_eq!(
            address("http://localhost.evil.example/"),
            Some(("localhost.evil.example", "", true))
        );
        for local in [
            "http://localhost:3000/",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://[::1]:8080/",
        ] {
            assert!(
                web_address(local).is_some_and(|address| !address.insecure),
                "{local}"
            );
        }
        assert_eq!(address("data:text/html,https://bank.example"), None);
    }

    #[test]
    fn a_backslash_ends_the_site_where_this_systems_engine_ends_it() {
        let url = "http://one.example\\@two.example/login";
        let loaded = if cfg!(target_os = "macos") {
            "two.example"
        } else {
            "one.example"
        };
        assert_eq!(
            web_address(url).map(|address| (address.host, address.insecure)),
            Some((loaded, true))
        );
        assert_eq!(display_title("", Some(url)), Some(loaded));
    }

    #[test]
    fn pages_load_only_web_schemes() {
        assert!(engine_loads("https://example.com"));
        assert!(engine_loads("about:blank"));
        assert!(engine_loads("blob:https://example.com/1"));
        assert!(!engine_loads("file:///etc/passwd"));
        assert!(!engine_loads("mailto:me@example.com"));
        assert!(!engine_loads("javascript:alert(1)"));
    }
}
