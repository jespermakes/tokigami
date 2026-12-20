//! Tokigami: the one list of tokigami.org pages the editor links to (Jesper Makes fork, SITE-1).
//!
//! Every "learn more" in the app, every Help menu row and the agent command `hyprcut.site.open`
//! take their address from [`PAGES`]. The site has to build exactly these pages; a page that is
//! not on the list is not linked from the app. No tracking parameters: a link is the bare page.
//!
//! The window opens a page in the default browser (`crates/ui-egui/src/hyprcut_site.rs`). Without
//! a window (the command line, a headless session) the commands answer the address and say that
//! nothing was opened.

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad};
use crate::{Result, Session};

/// The site.
pub const BASE: &str = "https://tokigami.org";
/// Where a problem is reported: the site's feedback page, which says how. It points there until
/// the public repository answers; then the row can take that repository's new-issue address.
pub const FEEDBACK: &str = "/feedback";

/// One page the app links to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// The key `hyprcut.site.open {"page": ...}` takes.
    pub key: &'static str,
    /// The path on [`BASE`], or a full address for a page that is not on the site.
    pub path: &'static str,
    /// What the page answers, for menus and accessible names (English, the translation key).
    pub title: &'static str,
}

/// Every page, in the order the site's menu should list them.
pub const PAGES: [Page; 11] = [
    Page { key: "home", path: "/", title: "Tokigami website" },
    Page { key: "manual", path: "/manual", title: "Tokigami manual" },
    Page { key: "start", path: "/manual/start", title: "How the Start page works" },
    Page { key: "record", path: "/manual/record", title: "How to record a voice-over" },
    Page { key: "vocut", path: "/vo-cut", title: "How to set up VO cut" },
    Page { key: "roughcut", path: "/rough-cut", title: "How to set up rough cut" },
    Page { key: "agents", path: "/agents", title: "How to cut with your own agent" },
    Page { key: "tips", path: "/tips", title: "Tips and tricks" },
    Page { key: "videos", path: "/videos", title: "Videos" },
    Page { key: "report", path: FEEDBACK, title: "Report a problem" },
    Page { key: "people", path: "/people", title: "Who makes Tokigami" },
];

/// Open any page: `{"page": key}`.
pub const OPEN: &str = "hyprcut.site.open";
/// The Help menu rows, each one page: (command id, menu label, page key).
pub const HELP: [(&str, &str, &str); 5] = [
    ("hyprcut.site.manual", "Tokigami Manual", "manual"),
    ("hyprcut.site.tips", "Tips and Tricks", "tips"),
    ("hyprcut.site.videos", "Videos", "videos"),
    ("hyprcut.site.report", "Report a Problem", "report"),
    ("hyprcut.site.home", "tokigami.org", "home"),
];

/// The page called `key`.
pub fn page(key: &str) -> Option<Page> {
    PAGES.iter().copied().find(|p| p.key == key)
}

/// The full address of the page called `key`.
pub fn url(key: &str) -> Option<String> {
    page(key).map(|p| if p.path.starts_with("https://") { p.path.to_string() } else { format!("{BASE}{}", p.path.trim_end_matches('/')) })
}

/// The page a site command asks for: a Help row's own page, or `params.page` for [`OPEN`].
pub fn asked(id: &str, params: &Value) -> std::result::Result<Page, String> {
    if let Some((_, _, key)) = HELP.iter().find(|(c, _, _)| *c == id) {
        return page(key).ok_or_else(|| format!("no page {key}"));
    }
    let key = params.get("page").and_then(Value::as_str).unwrap_or("home");
    page(key).ok_or_else(|| format!("no page called {key}: one of {}", PAGES.iter().map(|p| p.key).collect::<Vec<_>>().join(", ")))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let mut v = vec![CommandSpec {
        id: OPEN,
        label: "Open a Page of the Tokigami Website",
        menu: &[],
        shortcut: None,
        params: r#"{"page":"home"|"manual"|"start"|"record"|"vocut"|"roughcut"|"agents"|"tips"|"videos"|"report"?}  (opens it in the default browser; answers its url)"#,
        enabled: always,
        run: headless,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }];
    // a run fn does not get its command id, so each Help row has its own
    let runs: [fn(&mut Session, &Value) -> Result<Value>; 5] = [manual, tips, videos, report, home];
    v.extend(HELP.iter().zip(runs).map(|(&(id, label, _), run)| CommandSpec {
        id,
        label,
        menu: &["Help"],
        shortcut: None,
        params: "{}  (opens the page in the default browser; answers its url)",
        enabled: always,
        run,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }));
    v
}

/// Without a window: the address, and that nothing was opened. The window answers every site
/// command before it gets here.
fn answer(id: &str, params: &Value) -> Result<Value> {
    let page = asked(id, params).map_err(|e| bad(id, e))?;
    Ok(json!({"page": page.key, "url": url(page.key), "opened": false, "note": "no window here: nothing was opened"}))
}

fn headless(_: &mut Session, params: &Value) -> Result<Value> {
    answer(OPEN, params)
}
fn manual(_: &mut Session, p: &Value) -> Result<Value> {
    answer(HELP[0].0, p)
}
fn tips(_: &mut Session, p: &Value) -> Result<Value> {
    answer(HELP[1].0, p)
}
fn videos(_: &mut Session, p: &Value) -> Result<Value> {
    answer(HELP[2].0, p)
}
fn report(_: &mut Session, p: &Value) -> Result<Value> {
    answer(HELP[3].0, p)
}
fn home(_: &mut Session, p: &Value) -> Result<Value> {
    answer(HELP[4].0, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_a_bare_https_address_on_the_site() {
        for p in PAGES {
            let u = url(p.key).expect("each page has an address");
            assert!(u.starts_with(BASE), "every link stays on the site, no repository that may not answer: {u}");
            assert!(!u.contains('?') && !u.contains('#'), "no tracking or fragments: {u}");
        }
        let keys: std::collections::HashSet<_> = PAGES.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), PAGES.len(), "one key per page");
    }

    #[test]
    fn help_rows_name_real_pages_and_open_asks_for_one() {
        for (id, _, key) in HELP {
            assert_eq!(asked(id, &json!({})).map(|p| p.key), Ok(key));
        }
        assert_eq!(asked(OPEN, &json!({"page": "record"})).map(|p| p.key), Ok("record"));
        assert!(asked(OPEN, &json!({"page": "nope"})).is_err());
    }

    #[test]
    fn headless_a_help_row_answers_its_own_page_and_opens_nothing() {
        let mut s = Session::default();
        for (id, _, key) in HELP {
            let r = s.execute(id, json!({})).expect("runs headless");
            assert_eq!((r["page"].as_str(), r["opened"].as_bool()), (Some(key), Some(false)), "{id}");
        }
    }
}
