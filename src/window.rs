//! A browser window: the native tao window, the browser-UI ("chrome") webview
//! and one content webview per tab.

use crate::tabs::TabStrip;
use crate::url_util;
use serde_json::json;
use tao::window::Window;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView};

pub type TabId = u64;

pub const TABSTRIP_H: f64 = 36.0;
pub const TOOLBAR_H: f64 = 40.0;
pub const BOOKMARKS_BAR_H: f64 = 30.0;
pub const FINDBAR_H: f64 = 38.0;

pub const ZOOM_LEVELS: &[f64] = &[
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

/// Next zoom level up (`dir > 0`) or down (`dir < 0`) from `current`.
pub fn step_zoom(current: f64, dir: i32) -> f64 {
    const EPS: f64 = 1e-6;
    if dir > 0 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|z| *z > current + EPS)
            .unwrap_or(*ZOOM_LEVELS.last().unwrap())
    } else if dir < 0 {
        ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|z| *z < current - EPS)
            .unwrap_or(ZOOM_LEVELS[0])
    } else {
        1.0
    }
}

pub struct Tab {
    pub id: TabId,
    pub webview: WebView,
    /// Real URL of the current page (internal pages as `http://rb.x/`).
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub loading: bool,
    pub zoom: f64,
    pub can_back: bool,
    pub can_forward: bool,
    /// Last URL recorded in history for this tab (avoids double-counting reloads).
    pub recorded_url: String,
    /// A document has loaded in this tab (false for tabs opened only to download).
    pub has_document: bool,
}

impl Tab {
    pub fn display_url(&self) -> String {
        let d = url_util::real_to_display(&self.url);
        // Like Chrome, the new tab page shows an empty address bar.
        if d == url_util::NEW_TAB_URL || d == "about:blank" {
            String::new()
        } else {
            d
        }
    }

    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let d = self.display_url();
        if d.is_empty() { "New Tab".into() } else { d }
    }

    pub fn refresh_nav_state(&mut self) {
        self.can_back = self.webview.can_go_back().unwrap_or(false);
        self.can_forward = self.webview.can_go_forward().unwrap_or(false);
    }
}

#[derive(Debug, Default, Clone)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub count: usize,
    pub index: usize,
}

pub struct BrowserWindow {
    pub window: Window,
    pub chrome: WebView,
    pub tabs: TabStrip<Tab>,
    pub private: bool,
    pub fullscreen: bool,
    pub find: FindState,
    pub chrome_ready: bool,
    pub show_bookmarks_bar: bool,
    /// Script calls queued until the chrome webview reports ready.
    pub pending_chrome_js: Vec<String>,
    /// The ⋮ menu popup, when open.
    pub popup: Option<WebView>,
    /// When the popup last closed (to make the ⋮ button toggle).
    pub popup_closed_at: Option<std::time::Instant>,
}

impl BrowserWindow {
    pub fn chrome_height(&self) -> f64 {
        if self.fullscreen {
            return 0.0;
        }
        let mut h = TABSTRIP_H + TOOLBAR_H;
        if self.show_bookmarks_bar {
            h += BOOKMARKS_BAR_H;
        }
        if self.find.open {
            h += FINDBAR_H;
        }
        h
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        self.window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor())
    }

    pub fn content_rect(&self) -> Rect {
        let size = self.logical_size();
        let ch = self.chrome_height();
        Rect {
            position: LogicalPosition::new(0.0, ch).into(),
            size: LogicalSize::new(size.width, (size.height - ch).max(0.0)).into(),
        }
    }

    pub fn chrome_rect(&self) -> Rect {
        let size = self.logical_size();
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(size.width, self.chrome_height().max(1.0)).into(),
        }
    }

    /// Position the chrome and all tab webviews for the current window size.
    pub fn layout(&self) {
        let _ = self.chrome.set_bounds(self.chrome_rect());
        let _ = self.chrome.set_visible(!self.fullscreen);
        let rect = self.content_rect();
        for t in self.tabs.iter() {
            let _ = t.webview.set_bounds(rect);
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.active()
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.active_mut()
    }

    pub fn tab_index(&self, id: TabId) -> Option<usize> {
        self.tabs.position(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.find_mut(|t| t.id == id)
    }

    /// Show only the active tab's webview.
    pub fn sync_visibility(&self) {
        let active = self.tabs.active().map(|t| t.id);
        for t in self.tabs.iter() {
            let _ = t.webview.set_visible(Some(t.id) == active);
        }
    }

    /// Run JS in the chrome webview (queued until it is ready).
    pub fn chrome_js(&mut self, js: String) {
        if self.chrome_ready {
            let _ = self.chrome.evaluate_script(&js);
        } else {
            self.pending_chrome_js.push(js);
        }
    }

    pub fn update_title(&self) {
        let base = self
            .active_tab()
            .map(|t| t.display_title())
            .unwrap_or_default();
        let suffix = if self.private {
            "Rust Browser (Private)"
        } else {
            "Rust Browser"
        };
        self.window.set_title(&if base.is_empty() {
            suffix.to_string()
        } else {
            format!("{base} - {suffix}")
        });
    }

    /// JSON for the tab strip part of the UI state.
    pub fn tabs_json(&self) -> serde_json::Value {
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "title": t.display_title(),
                    "favicon": t.favicon,
                    "loading": t.loading,
                })
            })
            .collect();
        serde_json::Value::Array(tabs)
    }
}

/// Make a JS call expression `fn(<json>)`.
pub fn js_call(func: &str, arg: &serde_json::Value) -> String {
    format!("{func}({arg})")
}

/// RGBA pixels of the app icon: a blue disc with a white ring and center dot,
/// anti-aliased. Generated in code so no image files or decoders are needed.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    let s = size as f32;
    let c = s / 2.0;
    // Coverage of a band between radii `a` and `b` at distance `d` (1px soft edges).
    let band =
        |d: f32, a: f32, b: f32| ((d - a + 0.5).clamp(0.0, 1.0)) * ((b - d + 0.5).clamp(0.0, 1.0));
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            let disc = band(d, -1.0, s * 0.47);
            let white = band(d, s * 0.25, s * 0.33).max(band(d, -1.0, s * 0.1));
            let blend = |blue: f32| (blue * (1.0 - white) + 255.0 * white).round() as u8;
            px.extend_from_slice(&[
                blend(26.0),
                blend(115.0),
                blend(232.0),
                (disc * 255.0).round() as u8,
            ]);
        }
    }
    px
}

pub fn app_icon() -> Option<tao::window::Icon> {
    tao::window::Icon::from_rgba(icon_rgba(64), 64, 64).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps() {
        assert_eq!(step_zoom(1.0, 1), 1.1);
        assert_eq!(step_zoom(1.0, -1), 0.9);
        assert_eq!(step_zoom(1.0, 0), 1.0);
        assert_eq!(step_zoom(5.0, 1), 5.0);
        assert_eq!(step_zoom(0.25, -1), 0.25);
        // off-grid values snap to the next level
        assert_eq!(step_zoom(1.05, 1), 1.1);
        assert_eq!(step_zoom(1.05, -1), 1.0);
    }

    #[test]
    fn js_call_escapes_json() {
        let s = js_call("rb.setState", &json!({"a": "</script>\"x"}));
        assert_eq!(s, r#"rb.setState({"a":"</script>\"x"})"#);
    }

    #[test]
    fn icon_is_round_and_sized() {
        let px = icon_rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "corner is transparent");
        let mid = ((32 * 64 + 32) * 4) as usize;
        assert_eq!(
            &px[mid..mid + 4],
            &[255, 255, 255, 255],
            "center dot is white"
        );
    }
}
