// SPDX-License-Identifier: GPL-3.0-only
//! Narrow, safe Rust session-handle bridge for LibreCore's Android Kotlin shell.
//!
//! All session state lives behind integer `SessionHandle` IDs so the future JNI shim (added when
//! the ARM64 NDK toolchain is configured and separately reviewed for `unsafe`) can expose a minimal
//! surface without leaking internal engine types across the native boundary.

use std::collections::HashMap;

use librecore_engine::{BrowserSession, EngineError};

/// Opaque handle referencing a `BrowserSession` owned by `NativeBridge`.
pub type SessionHandle = u64;

/// Rendered RGBA frame returned across the native bridge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameBufferOutput {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Safe handle table managing `BrowserSession` instances for a platform shell.
#[derive(Default)]
pub struct NativeBridge {
    next_id: u64,
    sessions: HashMap<SessionHandle, BrowserSession>,
}

impl NativeBridge {
    /// Creates an empty bridge.
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: 1,
            sessions: HashMap::new(),
        }
    }

    /// Allocates a new browser session (tab) and returns its handle.
    pub fn create_session(&mut self) -> SessionHandle {
        let handle = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.sessions.insert(handle, BrowserSession::new());
        handle
    }

    /// Destroys a browser session, returning `true` if it existed.
    pub fn destroy_session(&mut self, handle: SessionHandle) -> bool {
        self.sessions.remove(&handle).is_some()
    }

    /// Loads HTML into a tab and returns the document title.
    pub fn load_html(
        &mut self,
        handle: SessionHandle,
        url: &str,
        html: &str,
    ) -> Result<String, BridgeError> {
        let session = self
            .sessions
            .get_mut(&handle)
            .ok_or(BridgeError::InvalidHandle)?;
        let page = session.load_html(url, html).map_err(BridgeError::Engine)?;
        Ok(page.title.clone())
    }

    /// Navigates backward in the tab's history, returning the new page title if moved.
    pub fn go_back(&mut self, handle: SessionHandle) -> Result<Option<String>, BridgeError> {
        let session = self
            .sessions
            .get_mut(&handle)
            .ok_or(BridgeError::InvalidHandle)?;
        let page = session.go_back().map_err(BridgeError::Engine)?;
        Ok(page.map(|p| p.title.clone()))
    }

    /// Navigates forward in the tab's history, returning the new page title if moved.
    pub fn go_forward(&mut self, handle: SessionHandle) -> Result<Option<String>, BridgeError> {
        let session = self
            .sessions
            .get_mut(&handle)
            .ok_or(BridgeError::InvalidHandle)?;
        let page = session.go_forward().map_err(BridgeError::Engine)?;
        Ok(page.map(|p| p.title.clone()))
    }

    /// Bookmarks the current page in the tab.
    pub fn bookmark_current(&mut self, handle: SessionHandle) -> Result<bool, BridgeError> {
        let session = self
            .sessions
            .get_mut(&handle)
            .ok_or(BridgeError::InvalidHandle)?;
        Ok(session.bookmark_current())
    }

    /// Renders the tab's current page into an RGBA8888 frame.
    pub fn render(
        &self,
        handle: SessionHandle,
        width: u32,
        height: u32,
        scroll_y: f64,
    ) -> Result<Option<FrameBufferOutput>, BridgeError> {
        let session = self
            .sessions
            .get(&handle)
            .ok_or(BridgeError::InvalidHandle)?;
        let Some(fb) = session.render(width as usize, height as usize, scroll_y) else {
            return Ok(None);
        };
        Ok(Some(FrameBufferOutput {
            width,
            height,
            pixels: fb.pixels,
        }))
    }
}

/// Errors returned by `NativeBridge`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BridgeError {
    InvalidHandle,
    Engine(EngineError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_multiple_tabs_navigation_bookmarks_and_rendering() {
        let mut bridge = NativeBridge::new();
        let tab = bridge.create_session();
        assert_eq!(
            bridge.load_html(
                tab,
                "https://example.org/1",
                "<title>Page 1</title><style>body { background-color: #112233; }</style><p>hi</p>",
            ),
            Ok("Page 1".to_owned())
        );
        assert_eq!(bridge.bookmark_current(tab), Ok(true));
        assert_eq!(
            bridge.load_html(tab, "https://example.org/2", "<title>Page 2</title>"),
            Ok("Page 2".to_owned())
        );
        assert_eq!(bridge.go_back(tab), Ok(Some("Page 1".to_owned())));
        assert_eq!(bridge.go_forward(tab), Ok(Some("Page 2".to_owned())));
        let frame = bridge
            .render(tab, 64, 48, 0.0)
            .expect("valid handle")
            .expect("frame rendered");
        assert_eq!(frame.pixels.len(), 64 * 48 * 4);
        assert!(bridge.destroy_session(tab));
        assert_eq!(
            bridge.load_html(tab, "https://example.org/", ""),
            Err(BridgeError::InvalidHandle)
        );
    }
}
