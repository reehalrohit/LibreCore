// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end experimental browser engine pipeline for LibreCore.
//!
//! Connects HTML parsing (`librecore-html`), DOM storage (`librecore-dom`), inline `<script>`
//! execution with a narrow origin-scoped DOM bridge (`librecore-js`), stylesheet extraction and
//! cascade (`librecore-css`), block/inline layout (`librecore-layout`), software rasterization
//! (`librecore-render`), and navigation history/bookmarks/origin storage/cookies (`librecore-net`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use librecore_css::{compute_styles, parse_stylesheet, Color, StyleMap, Stylesheet};
use librecore_dom::{DomError, DomTree, NodeId, NodeKind};
use librecore_html::{parse_document, DocumentMode};
use librecore_js::{eval_with_globals, JsError, Limits, Value};
use librecore_layout::{layout_document, FixedCharMeasurer, LayoutBox};
use librecore_net::{CookieJar, Origin, OriginStorage, Url, UrlError};
use librecore_render::{build_display_list, DisplayList, Framebuffer};

/// Errors produced by `BrowserSession`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EngineError {
    Url(UrlError),
    Dom(DomError),
    Script(JsError),
}

impl From<UrlError> for EngineError {
    fn from(value: UrlError) -> Self {
        Self::Url(value)
    }
}

impl From<DomError> for EngineError {
    fn from(value: DomError) -> Self {
        Self::Dom(value)
    }
}

/// Snapshot of a loaded page ready for inspection or rendering.
#[derive(Debug)]
pub struct LoadedPage {
    pub url: Url,
    pub origin: Origin,
    pub mode: DocumentMode,
    pub title: String,
    pub tree: DomTree,
    pub stylesheets: Vec<Stylesheet>,
    pub styles: StyleMap,
    pub console_log: Vec<String>,
    pub script_errors: Vec<JsError>,
}

/// A saved history entry.
#[derive(Clone, Debug)]
struct HistoryEntry {
    url: String,
    html: String,
}

/// A saved browser bookmark.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

/// Origin-scoped permission decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    Scripts,
    Storage,
    Notifications,
}

/// Stateful experimental browser session integrating all Phase 1–5 engine subsystems.
pub struct BrowserSession {
    current: Option<LoadedPage>,
    history: Vec<HistoryEntry>,
    history_index: Option<usize>,
    pub bookmarks: Vec<Bookmark>,
    pub storage: OriginStorage,
    pub cookies: CookieJar,
    permissions: HashMap<(Origin, PermissionKind), bool>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum PermissionKind {
    Scripts,
    Storage,
    Notifications,
}

impl From<Permission> for PermissionKind {
    fn from(value: Permission) -> Self {
        match value {
            Permission::Scripts => Self::Scripts,
            Permission::Storage => Self::Storage,
            Permission::Notifications => Self::Notifications,
        }
    }
}

impl Default for BrowserSession {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserSession {
    /// Creates a new empty browser session.
    #[must_use]
    pub fn new() -> Self {
        Self {
            current: None,
            history: Vec::new(),
            history_index: None,
            bookmarks: Vec::new(),
            storage: OriginStorage::new(),
            cookies: CookieJar::new(),
            permissions: HashMap::new(),
        }
    }

    /// Sets an explicit permission override for an origin.
    pub fn set_permission(&mut self, origin: &Origin, permission: Permission, allowed: bool) {
        self.permissions
            .insert((origin.clone(), permission.into()), allowed);
    }

    /// Checks whether a permission is allowed for an origin (scripts/storage default allow, notifications default deny).
    #[must_use]
    pub fn is_permission_allowed(&self, origin: &Origin, permission: Permission) -> bool {
        if let Some(explicit) = self.permissions.get(&(origin.clone(), permission.into())) {
            return *explicit;
        }
        match permission {
            Permission::Scripts => true,
            Permission::Storage => !matches!(origin, Origin::Opaque),
            Permission::Notifications => false,
        }
    }

    /// Adds a bookmark for the current page if one is loaded.
    pub fn bookmark_current(&mut self) -> bool {
        let Some(page) = &self.current else {
            return false;
        };
        let url = format_url(&page.url);
        if self.bookmarks.iter().any(|b| b.url == url) {
            return false;
        }
        self.bookmarks.push(Bookmark {
            title: page.title.clone(),
            url,
        });
        true
    }

    /// Loads an HTML document at `url`, executes inline scripts (when permitted), computes styles,
    /// and pushes the entry onto the navigation history.
    pub fn load_html(&mut self, url: &str, html: &str) -> Result<&LoadedPage, EngineError> {
        let page = self.build_page(url, html)?;
        if let Some(idx) = self.history_index {
            self.history.truncate(idx + 1);
        }
        self.history.push(HistoryEntry {
            url: url.to_owned(),
            html: html.to_owned(),
        });
        self.history_index = Some(self.history.len() - 1);
        self.current = Some(page);
        Ok(self.current.as_ref().expect("just inserted"))
    }

    /// Returns whether backward navigation is available.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.history_index.is_some_and(|idx| idx > 0)
    }

    /// Returns whether forward navigation is available.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        self.history_index
            .is_some_and(|idx| idx + 1 < self.history.len())
    }

    /// Navigates backward in history, reloading the previous document.
    pub fn go_back(&mut self) -> Result<Option<&LoadedPage>, EngineError> {
        let Some(idx) = self.history_index.filter(|idx| *idx > 0) else {
            return Ok(None);
        };
        let target_idx = idx - 1;
        let entry = self.history[target_idx].clone();
        let page = self.build_page(&entry.url, &entry.html)?;
        self.history_index = Some(target_idx);
        self.current = Some(page);
        Ok(self.current.as_ref())
    }

    /// Navigates forward in history, reloading the next document.
    pub fn go_forward(&mut self) -> Result<Option<&LoadedPage>, EngineError> {
        let Some(idx) = self
            .history_index
            .filter(|idx| *idx + 1 < self.history.len())
        else {
            return Ok(None);
        };
        let target_idx = idx + 1;
        let entry = self.history[target_idx].clone();
        let page = self.build_page(&entry.url, &entry.html)?;
        self.history_index = Some(target_idx);
        self.current = Some(page);
        Ok(self.current.as_ref())
    }

    /// Returns the currently loaded page, if any.
    #[must_use]
    pub fn current_page(&self) -> Option<&LoadedPage> {
        self.current.as_ref()
    }

    /// Computes the layout tree for the current page at `viewport_width`.
    #[must_use]
    pub fn layout(&self, viewport_width: f64) -> Option<LayoutBox> {
        let page = self.current.as_ref()?;
        layout_document(
            &page.tree,
            &page.styles,
            viewport_width,
            &FixedCharMeasurer::default(),
        )
    }

    /// Builds a display list for the current page at `viewport_width`.
    #[must_use]
    pub fn display_list(&self, viewport_width: f64) -> Option<DisplayList> {
        let layout = self.layout(viewport_width)?;
        Some(build_display_list(&layout))
    }

    /// Renders the current page to an RGBA software framebuffer.
    #[must_use]
    pub fn render(&self, width: usize, height: usize, scroll_y: f64) -> Option<Framebuffer> {
        let display_list = self.display_list(width as f64)?;
        let mut fb = Framebuffer::new(width, height, Color::WHITE);
        fb.paint(&display_list, 0.0, scroll_y);
        Some(fb)
    }

    fn build_page(&mut self, raw_url: &str, html: &str) -> Result<LoadedPage, EngineError> {
        let url = Url::parse(raw_url)?;
        let origin = url.origin();
        let parsed = parse_document(html)?;
        let mut tree = parsed.tree;

        let mut console_log = Vec::new();
        let mut script_errors = Vec::new();

        if self.is_permission_allowed(&origin, Permission::Scripts) {
            let scripts = collect_element_texts(&tree, "script");
            if !scripts.is_empty() {
                let tree_cell = Rc::new(RefCell::new(tree));
                let log_cell = Rc::new(RefCell::new(console_log));
                let storage_allowed = self.is_permission_allowed(&origin, Permission::Storage);
                let storage_cell = Rc::new(RefCell::new(std::mem::take(&mut self.storage)));

                let globals = build_js_globals(
                    &origin,
                    Rc::clone(&tree_cell),
                    Rc::clone(&log_cell),
                    Rc::clone(&storage_cell),
                    storage_allowed,
                );
                for script in scripts {
                    if let Err(err) = eval_with_globals(&script, globals.clone(), Limits::default())
                    {
                        script_errors.push(err);
                    }
                }
                drop(globals);

                self.storage = Rc::try_unwrap(storage_cell)
                    .map(RefCell::into_inner)
                    .unwrap_or_else(|rc| rc.borrow().clone());
                tree = Rc::try_unwrap(tree_cell)
                    .map(RefCell::into_inner)
                    .unwrap_or_else(|rc| std::mem::take(&mut *rc.borrow_mut()));
                console_log = Rc::try_unwrap(log_cell)
                    .map(RefCell::into_inner)
                    .unwrap_or_else(|rc| rc.borrow().clone());
            }
        }

        let stylesheets: Vec<Stylesheet> = collect_element_texts(&tree, "style")
            .into_iter()
            .map(|css| parse_stylesheet(&css))
            .collect();
        let styles = compute_styles(&tree, &stylesheets);
        let title = collect_element_texts(&tree, "title")
            .into_iter()
            .next()
            .unwrap_or_default();

        Ok(LoadedPage {
            url,
            origin,
            mode: parsed.mode,
            title,
            tree,
            stylesheets,
            styles,
            console_log,
            script_errors,
        })
    }
}

fn build_js_globals(
    origin: &Origin,
    tree: Rc<RefCell<DomTree>>,
    console_log: Rc<RefCell<Vec<String>>>,
    storage: Rc<RefCell<OriginStorage>>,
    storage_allowed: bool,
) -> Vec<(String, Value)> {
    // console.log(...)
    let console_map = Rc::new(RefCell::new(HashMap::new()));
    let log_ref = Rc::clone(&console_log);
    console_map.borrow_mut().insert(
        "log".to_owned(),
        Value::native_fn(move |args| {
            let line = args
                .iter()
                .map(Value::to_js_string)
                .collect::<Vec<_>>()
                .join(" ");
            log_ref.borrow_mut().push(line);
            Ok(Value::Undefined)
        }),
    );

    // document.getElementById(id) -> { getText(), setText(s), getAttr(k), setAttr(k, v) } | null
    let document_map = Rc::new(RefCell::new(HashMap::new()));
    let tree_ref = Rc::clone(&tree);
    document_map.borrow_mut().insert(
        "getElementById".to_owned(),
        Value::native_fn(move |args| {
            let id = args.first().map_or(String::new(), Value::to_js_string);
            let found = {
                let borrowed = tree_ref.borrow();
                borrowed
                    .get_element_by_id(borrowed.document_node(), &id)
                    .ok()
                    .flatten()
            };
            let Some(node_id) = found else {
                return Ok(Value::Null);
            };
            Ok(make_element_handle(Rc::clone(&tree_ref), node_id))
        }),
    );

    // localStorage.{getItem, setItem, removeItem} scoped strictly to this page's Origin
    let ls_map = Rc::new(RefCell::new(HashMap::new()));
    let origin_get = origin.clone();
    let storage_get = Rc::clone(&storage);
    ls_map.borrow_mut().insert(
        "getItem".to_owned(),
        Value::native_fn(move |args| {
            if !storage_allowed {
                return Ok(Value::Null);
            }
            let key = args.first().map_or(String::new(), Value::to_js_string);
            Ok(storage_get
                .borrow()
                .get(&origin_get, &key)
                .map_or(Value::Null, |val| Value::String(val.to_owned())))
        }),
    );
    let origin_set = origin.clone();
    let storage_set = Rc::clone(&storage);
    ls_map.borrow_mut().insert(
        "setItem".to_owned(),
        Value::native_fn(move |args| {
            if !storage_allowed {
                return Ok(Value::Undefined);
            }
            let key = args.first().map_or(String::new(), Value::to_js_string);
            let val = args.get(1).map_or(String::new(), Value::to_js_string);
            storage_set.borrow_mut().set(&origin_set, key, val);
            Ok(Value::Undefined)
        }),
    );
    let origin_rm = origin.clone();
    let storage_rm = Rc::clone(&storage);
    ls_map.borrow_mut().insert(
        "removeItem".to_owned(),
        Value::native_fn(move |args| {
            if !storage_allowed {
                return Ok(Value::Undefined);
            }
            let key = args.first().map_or(String::new(), Value::to_js_string);
            storage_rm.borrow_mut().remove(&origin_rm, &key);
            Ok(Value::Undefined)
        }),
    );

    vec![
        ("console".to_owned(), Value::Object(console_map)),
        ("document".to_owned(), Value::Object(document_map)),
        ("localStorage".to_owned(), Value::Object(ls_map)),
    ]
}

fn make_element_handle(tree: Rc<RefCell<DomTree>>, node_id: NodeId) -> Value {
    let map = Rc::new(RefCell::new(HashMap::new()));

    let t_get = Rc::clone(&tree);
    map.borrow_mut().insert(
        "getText".to_owned(),
        Value::native_fn(move |_| {
            let text = t_get
                .borrow()
                .text_content(node_id)
                .ok()
                .flatten()
                .unwrap_or_default();
            Ok(Value::String(text))
        }),
    );

    let t_set = Rc::clone(&tree);
    map.borrow_mut().insert(
        "setText".to_owned(),
        Value::native_fn(move |args| {
            let next_text = args.first().map_or(String::new(), Value::to_js_string);
            let mut dom = t_set.borrow_mut();
            let existing = dom
                .children(node_id)
                .map(|c| c.to_vec())
                .unwrap_or_default();
            for child in existing {
                let _ = dom.destroy_subtree(child);
            }
            if let Ok(text_node) = dom.create_text(next_text) {
                let _ = dom.append_child(node_id, text_node);
            }
            Ok(Value::Undefined)
        }),
    );

    let t_attr_get = Rc::clone(&tree);
    map.borrow_mut().insert(
        "getAttr".to_owned(),
        Value::native_fn(move |args| {
            let name = args.first().map_or(String::new(), Value::to_js_string);
            Ok(t_attr_get
                .borrow()
                .get_attribute(node_id, &name)
                .ok()
                .flatten()
                .map_or(Value::Null, |v| Value::String(v.to_owned())))
        }),
    );

    let t_attr_set = Rc::clone(&tree);
    map.borrow_mut().insert(
        "setAttr".to_owned(),
        Value::native_fn(move |args| {
            let name = args.first().map_or(String::new(), Value::to_js_string);
            let val = args.get(1).map_or(String::new(), Value::to_js_string);
            let _ = t_attr_set.borrow_mut().set_attribute(node_id, name, val);
            Ok(Value::Undefined)
        }),
    );

    Value::Object(map)
}

fn collect_element_texts(tree: &DomTree, tag_name: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut stack = vec![tree.document_node()];
    while let Some(node) = stack.pop() {
        if let Ok(NodeKind::Element { local_name, .. }) = tree.node_kind(node) {
            if local_name.eq_ignore_ascii_case(tag_name) {
                if let Ok(Some(text)) = tree.text_content(node) {
                    results.push(text);
                }
                continue;
            }
        }
        if let Ok(children) = tree.children(node) {
            for child in children.iter().rev().copied() {
                stack.push(child);
            }
        }
    }
    results
}

fn format_url(url: &Url) -> String {
    let mut out = format!("{}://{}", url.scheme, url.host);
    if let Some(port) = url.port {
        out.push(':');
        out.push_str(&port.to_string());
    }
    out.push_str(&url.path);
    if let Some(query) = &url.query {
        out.push('?');
        out.push_str(query);
    }
    if let Some(fragment) = &url.fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_script_mutates_dom_applies_css_and_renders_framebuffer() {
        let mut session = BrowserSession::new();
        let html = r#"
            <!doctype html>
            <html>
              <head>
                <title>LibreCore Demo</title>
                <style>
                  body { margin: 0; }
                  #box { width: 50px; height: 24px; background-color: #00aa00; }
                </style>
                <script>
                  localStorage.setItem("greeting", "updated");
                  console.log("loaded");
                </script>
              </head>
              <body>
                <div id="box">initial</div>
                <script>
                  const el = document.getElementById("box");
                  el.setText(localStorage.getItem("greeting"));
                </script>
              </body>
            </html>
        "#;
        let page = session
            .load_html("https://example.org/demo", html)
            .expect("page loads");
        assert_eq!(page.mode, DocumentMode::NoQuirks);
        assert_eq!(page.title, "LibreCore Demo");
        assert!(page.script_errors.is_empty(), "{:?}", page.script_errors);
        assert_eq!(page.console_log, vec!["loaded".to_owned()]);

        let box_id = page
            .tree
            .get_element_by_id(page.tree.document_node(), "box")
            .unwrap()
            .unwrap();
        assert_eq!(
            page.tree.text_content(box_id),
            Ok(Some("updated".to_owned()))
        );

        let fb = session.render(100, 60, 0.0).expect("rendered framebuffer");
        // Background pixel in top margin of #box (above the placeholder text glyph).
        assert_eq!(
            fb.pixel(2, 2),
            Some(Color {
                r: 0,
                g: 170,
                b: 0,
                a: 255
            })
        );
        // Placeholder glyph pixels for "updated" are painted in black over the green background.
        let has_glyph = (0..50).any(|x| (0..24).any(|y| fb.pixel(x, y) == Some(Color::BLACK)));
        assert!(has_glyph, "expected painted text glyph pixels inside #box");
    }

    #[test]
    fn isolates_storage_across_origins_and_tracks_history_and_bookmarks() {
        let mut session = BrowserSession::new();
        session
            .load_html(
                "https://alpha.example/",
                "<title>Alpha</title><script>localStorage.setItem('k', 'a');</script>",
            )
            .unwrap();
        assert!(session.bookmark_current());
        assert_eq!(session.bookmarks.len(), 1);

        session
            .load_html(
                "https://beta.example/",
                "<title>Beta</title><script>console.log(localStorage.getItem('k'));</script>",
            )
            .unwrap();
        assert_eq!(
            session.current_page().unwrap().console_log,
            vec!["null".to_owned()]
        );
        assert!(session.can_go_back());
        assert!(!session.can_go_forward());

        session.go_back().unwrap();
        assert_eq!(session.current_page().unwrap().title, "Alpha");
        assert!(session.can_go_forward());

        session.go_forward().unwrap();
        assert_eq!(session.current_page().unwrap().title, "Beta");
    }
}
