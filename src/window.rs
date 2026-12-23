// SPDX-License-Identifier: GPL-3.0-or-later
//! A browser window: the native tao window, the browser-UI ("chrome") webview
//! and one content webview per tab.

use crate::tabs::TabStrip;
use crate::url_util;
use serde_json::json;
use tao::window::Window;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView};

pub type TabId = u64;

/// Command bar (title bar with navigation and the address bar).
pub const COMMAND_H: f64 = 46.0;
/// Tab shelf below the command bar (horizontal tabs).
pub const SHELF_H: f64 = 40.0;
/// Width of the tab sidebar (vertical tabs).
pub const SIDEBAR_W: f64 = 248.0;
pub const BOOKMARKS_BAR_H: f64 = 30.0;
pub const FINDBAR_H: f64 = 44.0;

pub const ZOOM_LEVELS: &[f64] = &[
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

/// Next zoom level up (`dir > 0`) or down (`dir < 0`) from `current`.
pub fn step_zoom(current: f64, dir: i32) -> f64 {
    const EPS: f64 = 1e-6;
    match dir.cmp(&0) {
        std::cmp::Ordering::Greater => ZOOM_LEVELS
            .iter()
            .copied()
            .find(|z| *z > current + EPS)
            .unwrap_or(*ZOOM_LEVELS.last().unwrap()),
        std::cmp::Ordering::Less => ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|z| *z < current - EPS)
            .unwrap_or(ZOOM_LEVELS[0]),
        std::cmp::Ordering::Equal => 1.0,
    }
}

pub struct Tab {
    pub id: TabId,
    /// The engine rendering this tab (WebView2, or Servo with the `servo-engine` feature).
    pub engine: Box<dyn crate::engine::Engine>,
    /// Real URL of the current page (internal pages as `http://ferrix.x/`).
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
    /// The tab shows Ferrix's error page for this (failed) URL.
    pub error_url: Option<String>,
    /// The error page is the certificate warning.
    pub cert_error: bool,
    /// When the error page was last shown (the same error again right after is
    /// ignored: a failing error page load must not loop).
    pub error_at: Option<std::time::Instant>,
    /// The error page was requested but has not started loading yet.
    pub error_pending: bool,
    /// Status of the error page shown (WebView2 status, or nav_errors::HTTPS_ONLY_STATUS).
    pub error_status: i32,
    /// When a load in this tab last ended without an error of its own (download
    /// started, stopped by the user): an UNKNOWN failure around then is not an error.
    pub quiet_at: Option<std::time::Instant>,
    /// HTTPS-only mode: (https address being tried, the http address asked for).
    pub upgraded: Option<(String, String)>,
    /// The tab shows a page's source (WebView2 reports the page's own address).
    pub view_source: bool,
    /// Pop-ups the page tried to open (blocked), newest last.
    pub blocked_popups: Vec<String>,
    /// The page looks like an article / shows the reader view.
    pub readerable: bool,
    pub reader: bool,
    /// Pinned tabs sit compactly at the start of the strip.
    pub pinned: bool,
    pub muted: bool,
    /// The page is playing sound.
    pub audible: bool,
    /// The tab group this tab is in.
    pub group: Option<crate::tab_groups::GroupId>,
    /// Last captured picture of the page (`data:image/jpeg` URL), for the hover card.
    pub thumb: Option<String>,
    /// Memory saver: when the tab stopped being shown (None while shown).
    pub hidden_since: Option<std::time::Instant>,
    /// Suspended by the memory saver (wakes up when shown).
    pub suspended: bool,
    /// The user typed into a form on this page and has not sent it.
    pub form_dirty: bool,
}

impl Tab {
    pub fn display_url(&self) -> String {
        let d = url_util::real_to_display(&self.url);
        if self.view_source && !d.starts_with("view-source:") {
            return format!("view-source:{d}");
        }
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
        self.can_back = self.engine.can_go_back();
        self.can_forward = self.engine.can_go_forward();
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
    /// The tab whose page asked for the fullscreen (a video's button); `None` for F11.
    pub page_fullscreen: Option<TabId>,
    /// Bounds and maximized state to go back to (and to save) while in fullscreen.
    pub before_fullscreen: Option<(Option<[f64; 4]>, bool)>,
    pub find: FindState,
    pub chrome_ready: bool,
    /// Pages to open once the browser UI is ready (the startup window when its first tab uses
    /// Servo: Servo starts on the UI thread and would hold the UI up).
    pub pending_tabs: Vec<String>,
    /// The setting; new tabs show the bar either way (`bookmarks_bar_visible`).
    pub show_bookmarks_bar: bool,
    /// Whether the last `layout` left room for the bookmarks bar.
    pub bookmarks_bar_laid_out: std::cell::Cell<bool>,
    /// Script calls queued until the chrome webview reports ready.
    pub pending_chrome_js: Vec<String>,
    /// The ⋮ menu popup, when open.
    pub popup: Option<crate::float::Floating>,
    /// When the popup last closed (to make the ⋮ button toggle).
    pub popup_closed_at: Option<std::time::Instant>,
    /// Tabs in a left sidebar instead of the shelf.
    pub vertical_tabs: bool,
    /// The Mica backdrop is active (the UI is drawn transparent over it).
    pub mica: bool,
    /// Tab groups of this window (members are adjacent tabs).
    pub groups: Vec<crate::tab_groups::TabGroup>,
    /// Hover card shown over a tab (created on first use, then shown/hidden).
    pub hovercard: Option<crate::float::Floating>,
    /// The tab the hover card currently describes.
    pub hovercard_tab: Option<TabId>,
    /// Address bar suggestions dropdown (created on first use, then shown/hidden).
    pub omni: Option<crate::float::Floating>,
    /// The rows the dropdown shows (empty when hidden).
    pub omni_rows: Vec<crate::omnibox::Suggestion>,
    /// The last address bar input: text, dropdown position (x, y, width), complete flag.
    pub omni_query: Option<(String, f64, f64, f64, bool)>,
    /// The search engine's latest suggestions: (query, phrases).
    pub omni_remote: (String, Vec<String>),
    /// The latest input in a new tab page's search box: (tab, text), to refresh its
    /// suggestions when the search engine answers.
    pub ntp_query: Option<(TabId, String)>,
    /// Closing: cookies and site data are being cleared first (clear on exit).
    pub clearing_site_data: bool,
    /// Permission requests waiting for a prompt (shown when their tab is active).
    pub perm_queue: std::collections::VecDeque<crate::permissions::Pending>,
    /// The permission prompt being shown (or about to open).
    pub perm_open: Option<crate::permissions::Pending>,
    /// The right-click the open page menu belongs to.
    pub page_menu: Option<crate::page_menu::Request>,
}

/// The window UI's backdrop color (`--bg` in ui/theme.css) for solid (non-Mica) windows
/// and the caption-button strip.
pub fn backdrop_rgb(dark: bool, private: bool) -> (u8, u8, u8) {
    if private {
        (0x0E, 0x1E, 0x22)
    } else if dark {
        (0x16, 0x19, 0x1B)
    } else {
        (0xEE, 0xEA, 0xE5)
    }
}

impl BrowserWindow {
    pub fn bookmarks_bar_visible(&self) -> bool {
        self.show_bookmarks_bar
            || self
                .active_tab()
                .is_some_and(|t| url_util::real_to_display(&t.url) == url_util::NEW_TAB_URL)
    }

    pub fn chrome_height(&self) -> f64 {
        if self.fullscreen {
            return 0.0;
        }
        let mut h = COMMAND_H + self.top_inset();
        if !self.vertical_tabs {
            h += SHELF_H;
        }
        if self.bookmarks_bar_visible() {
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

    /// Part of the client area above the screen edge when maximized (logical px).
    pub fn top_inset(&self) -> f64 {
        if self.fullscreen || !self.window.is_maximized() {
            return 0.0;
        }
        f64::from(crate::frame::resize_border(self.hwnd())) / self.window.scale_factor()
    }

    /// Width taken by the tab sidebar on the left.
    pub fn sidebar_width(&self) -> f64 {
        if self.vertical_tabs && !self.fullscreen {
            SIDEBAR_W
        } else {
            0.0
        }
    }

    /// Where the page webviews go (logical px).
    pub fn content_rect(&self) -> Rect {
        let size = self.logical_size();
        let (x, y) = (self.sidebar_width(), self.chrome_height());
        Rect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new((size.width - x).max(0.0), (size.height - y).max(0.0)).into(),
        }
    }

    /// The browser-UI webview covers the whole client area, below the page webviews;
    /// what shows of it is the command bar, the tab shelf/sidebar and the bars.
    pub fn chrome_rect(&self) -> Rect {
        let size = self.logical_size();
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(size.width.max(1.0), size.height.max(1.0)).into(),
        }
    }

    pub fn hwnd(&self) -> windows::Win32::Foundation::HWND {
        use tao::platform::windows::WindowExtWindows;
        windows::Win32::Foundation::HWND(self.window.hwnd() as _)
    }

    /// What the next start opens the window with: the outer rectangle in logical px when not
    /// maximized, and whether it is maximized. Outer, because the inner size is not stable
    /// across restarts (the custom frame removes the caption after creation).
    pub fn geometry(&self) -> (Option<[f64; 4]>, bool) {
        if let Some(g) = self.before_fullscreen {
            return g;
        }
        let sf = self.window.scale_factor();
        let bounds = crate::frame::normal_bounds(self.hwnd()).map(|r| {
            [r.left, r.top, r.right - r.left, r.bottom - r.top].map(|v| f64::from(v) / sf)
        });
        (bounds, self.window.is_maximized())
    }

    /// Position the chrome and all tab webviews for the current window size.
    pub fn layout(&self) {
        self.bookmarks_bar_laid_out.set(self.bookmarks_bar_visible());
        let _ = self.chrome.set_bounds(self.chrome_rect());
        let _ = self.chrome.set_visible(!self.fullscreen);
        self.clip_chrome();
        let rect = self.content_rect();
        for t in self.tabs.iter() {
            #[cfg(feature = "servo-engine")]
            if let Some(s) = t.engine.servo() {
                s.set_scale(self.window.scale_factor());
            }
            t.engine.set_bounds(rect);
        }
    }

    /// The browser-UI webview covers the whole client area (it draws the window buttons
    /// itself), below the page webviews. While a Servo page is shown, its area is cut out of it.
    ///
    /// WebView2 draws through DirectComposition, and DWM puts that above what ordinary child
    /// windows present, whatever their order: the UI webview's layer covered Servo's page window
    /// (fully without Mica; with Mica its see-through layer still let only about half of the page
    /// through, so Servo pages looked darker in dark mode and washed out in light mode). WebView2
    /// page tabs are composited themselves and are not affected. See DECISIONS.md.
    pub fn clip_chrome(&self) {
        use wry::WebViewExtWindows;
        let size = self.window.inner_size();
        #[cfg(feature = "servo-engine")]
        let hole = self
            .tabs
            .active()
            .filter(|t| t.engine.servo().is_some() && !self.fullscreen)
            .map(|_| {
                let scale = self.window.scale_factor();
                let r = self.content_rect();
                let p: wry::dpi::PhysicalPosition<i32> = r.position.to_physical(scale);
                let s: wry::dpi::PhysicalSize<i32> = r.size.to_physical(scale);
                windows::Win32::Foundation::RECT {
                    left: p.x,
                    top: p.y,
                    right: p.x + s.width,
                    bottom: p.y + s.height,
                }
            });
        #[cfg(not(feature = "servo-engine"))]
        let hole = None;
        crate::frame::clip_child(
            self.chrome.hwnd(),
            size.width as i32,
            size.height as i32,
            hole,
        );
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

    /// Number of pinned tabs (they are always the leading ones).
    pub fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|t| t.pinned).count()
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.find_mut(|t| t.id == id)
    }

    /// Show only the active tab's webview; none while the window is minimized (hidden pages are
    /// throttled by the engine, so a minimized window costs almost no CPU).
    /// Hidden pages also get a low memory target, and their hidden time is tracked for the memory
    /// saver; a suspended page wakes up by itself when shown.
    pub fn sync_visibility(&mut self) {
        self.clip_chrome();
        let active = self.tabs.active().map(|t| t.id);
        let minimized = self.window.is_minimized();
        for t in self.tabs.iter_mut() {
            let visible = Some(t.id) == active && !minimized;
            t.engine.set_visible(visible);
            if visible {
                if t.hidden_since.take().is_some()
                    && let Some(wv) = t.engine.wv2()
                {
                    crate::wv2::set_memory_low(wv, false);
                }
                t.suspended = false;
            } else if t.hidden_since.is_none() {
                t.hidden_since = Some(std::time::Instant::now());
                crate::memory_saver::arm(true);
                if let Some(wv) = t.engine.wv2() {
                    crate::wv2::set_memory_low(wv, true);
                }
            }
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
        let base = self.active_tab().map_or_default(Tab::display_title);
        let suffix = if self.private {
            "Ferrix (Private)"
        } else {
            "Ferrix"
        };
        self.window.set_title(&if base.is_empty() {
            suffix.to_string()
        } else {
            format!("{base} - {suffix}")
        });
    }

    /// The group id of every tab, in strip order.
    pub fn group_seq(&self) -> Vec<Option<crate::tab_groups::GroupId>> {
        self.tabs.iter().map(|t| t.group).collect()
    }

    /// Where a tab dragged with the pointer in `layout` lands in this window's strip
    /// (`tab_drop::drop_zone`); `pinned` for a pinned tab (from this window or another).
    pub fn drop_zone(
        &self,
        id: TabId,
        pinned: bool,
        layout: &crate::tab_drop::Layout,
    ) -> crate::tab_drop::Drop {
        let slots = self.slots();
        let shut: Vec<_> = self
            .groups
            .iter()
            .filter(|g| g.collapsed)
            .map(|g| g.id)
            .collect();
        crate::tab_drop::drop_zone(&slots, &shut, id, pinned, layout)
    }

    /// Where a group dragged with the pointer in `layout` lands (`tab_drop::group_zone`).
    pub fn group_zone(
        &self,
        id: crate::tab_groups::GroupId,
        layout: &crate::tab_drop::Layout,
    ) -> crate::tab_drop::Drop {
        crate::tab_drop::group_zone(&self.slots(), id, layout)
    }

    fn slots(&self) -> Vec<crate::tab_drop::Slot> {
        self.tabs
            .iter()
            .map(|t| crate::tab_drop::Slot {
                id: t.id,
                group: t.group,
                pinned: t.pinned,
            })
            .collect()
    }

    pub fn group_mut(
        &mut self,
        id: crate::tab_groups::GroupId,
    ) -> Option<&mut crate::tab_groups::TabGroup> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// Drop groups that lost all their tabs.
    pub fn prune_groups(&mut self) {
        let empty = crate::tab_groups::empty_groups(&self.groups, &self.group_seq());
        self.groups.retain(|g| !empty.contains(&g.id));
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
                    "url": t.display_url(),
                    "favicon": t.favicon,
                    "loading": t.loading,
                    "pinned": t.pinned,
                    "muted": t.muted,
                    "audible": t.audible,
                    "group": t.group,
                    "sleeping": t.suspended,
                })
            })
            .collect();
        serde_json::Value::Array(tabs)
    }
}

/// Whether a client point (logical px) is over the tab strip of a window: the tab shelf
/// (and the command bar above it) for horizontal tabs, the sidebar for vertical tabs.
pub fn in_tab_drop_zone(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    inset: f64,
    vertical: bool,
) -> bool {
    if x < 0.0 || x > width || y < 0.0 || y > height {
        return false;
    }
    if vertical {
        y < inset + COMMAND_H || x <= SIDEBAR_W
    } else {
        y <= inset + COMMAND_H + SHELF_H
    }
}

/// Make a JS call expression `fn(<json>)`.
pub fn js_call(func: &str, arg: &serde_json::Value) -> String {
    format!("{func}({arg})")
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
    fn tab_drop_zone() {
        // horizontal: command bar + shelf
        assert!(in_tab_drop_zone(300.0, 60.0, 1000.0, 800.0, 0.0, false));
        assert!(in_tab_drop_zone(300.0, 10.0, 1000.0, 800.0, 0.0, false));
        assert!(!in_tab_drop_zone(300.0, 200.0, 1000.0, 800.0, 0.0, false));
        assert!(!in_tab_drop_zone(-5.0, 60.0, 1000.0, 800.0, 0.0, false));
        // maximized: inset moves the shelf down
        assert!(in_tab_drop_zone(300.0, 90.0, 1000.0, 800.0, 8.0, false));
        // vertical: sidebar
        assert!(in_tab_drop_zone(100.0, 500.0, 1000.0, 800.0, 0.0, true));
        assert!(!in_tab_drop_zone(400.0, 500.0, 1000.0, 800.0, 0.0, true));
        assert!(!in_tab_drop_zone(100.0, 900.0, 1000.0, 800.0, 0.0, true));
    }

    #[test]
    fn js_call_escapes_json() {
        let s = js_call("rb.setState", &json!({"a": "</script>\"x"}));
        assert_eq!(s, r#"rb.setState({"a":"</script>\"x"})"#);
    }
}
