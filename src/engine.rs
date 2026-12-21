// SPDX-License-Identifier: GPL-3.0-or-later
//! The rendering engine of a tab (phase 3, S1). The browser UI drives every tab through [`Engine`];
//! WebView2 (`wry::WebView`, the default) and Servo (feature `servo-engine`) implement it.
//!
//! Engine events (load started/finished, title, address, new-window requests, downloads) come back as
//! `UserEvent`s through the event loop proxy, the same for both engines, so the app handles them once.
//! Features only one engine has are listed in [`Caps`]; the UI greys them out for the other engine
//! (`unsupported_reason`) instead of failing.

use wry::{Rect, WebView};

/// Which engine renders a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    #[default]
    WebView2,
    Servo,
}

impl EngineKind {
    /// Name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            EngineKind::WebView2 => "WebView2",
            EngineKind::Servo => "Servo",
        }
    }

    /// Parse a setting / message value; unknown values are WebView2.
    pub fn parse(s: &str) -> EngineKind {
        if s.eq_ignore_ascii_case("servo") {
            EngineKind::Servo
        } else {
            EngineKind::WebView2
        }
    }

    /// Whether this build can create tabs of this kind.
    pub fn available(self) -> bool {
        match self {
            EngineKind::WebView2 => true,
            EngineKind::Servo => cfg!(feature = "servo-engine"),
        }
    }
}

/// What an engine can do beyond the basics every engine has (navigate, history, reload/stop,
/// zoom, find, scripts, screenshots).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Caps {
    pub devtools: bool,
    pub print: bool,
    pub save_as: bool,
    pub view_source: bool,
    pub pip: bool,
    pub mute: bool,
    pub extensions: bool,
    pub reader: bool,
    pub ad_blocker: bool,
    pub downloads: bool,
    pub permissions: bool,
    pub passwords: bool,
    pub suspend: bool,
    pub private_mode: bool,
}

impl Caps {
    pub const WEBVIEW2: Caps = Caps {
        devtools: true,
        print: true,
        save_as: true,
        view_source: true,
        pip: true,
        mute: true,
        extensions: true,
        reader: true,
        ad_blocker: true,
        downloads: true,
        permissions: true,
        passwords: true,
        suspend: true,
        private_mode: true,
    };

    /// Servo tabs (phase 3; see ferrix://engines for the reasons).
    pub const SERVO: Caps = Caps {
        devtools: false,
        print: false,
        save_as: false,
        view_source: false,
        pip: false,
        mute: false,
        extensions: false,
        reader: false,
        ad_blocker: true,
        downloads: false,
        permissions: false,
        passwords: false,
        suspend: false,
        // Servo keeps cookies and storage in memory only (no profile folder is given to it).
        private_mode: false, // private windows always use WebView2 (see engine_allowed)
    };
}

/// Whether an engine can show this page. `view-source:` and other special schemes need WebView2;
/// Servo shows web pages, files and Ferrix's own pages (ferrix://, real form `http://ferrix.*/`).
pub fn engine_can_open(kind: EngineKind, url: &str) -> bool {
    match kind {
        EngineKind::WebView2 => true,
        EngineKind::Servo => {
            crate::url_util::is_internal(url)
                || (url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("file:")
                    || url.starts_with("data:")
                    || url == "about:blank")
        }
    }
}

/// Whether a tab may use this engine for `url`. Private windows always use WebView2: all Servo
/// tabs share one in-memory cookie jar, so a private Servo tab would share sign-ins with normal
/// Servo tabs.
/// The engine for one of Ferrix's own pages: Servo when the setting is on, this build has Servo and
/// Servo has not failed on an internal page this session; private windows always WebView2.
pub fn internal_engine(servo_setting: bool, private: bool, servo_failed: bool) -> EngineKind {
    if servo_setting
        && !servo_failed
        && engine_allowed(EngineKind::Servo, "http://ferrix.newtab/", private)
    {
        EngineKind::Servo
    } else {
        EngineKind::WebView2
    }
}

pub fn engine_allowed(kind: EngineKind, url: &str, private: bool) -> bool {
    kind.available() && !(private && kind == EngineKind::Servo) && engine_can_open(kind, url)
}

/// Whether a browser action (shortcut / menu action name) works with these engine features.
/// Actions not listed work with every engine.
pub fn action_supported(action: &str, caps: &Caps) -> bool {
    match action {
        "devtools" => caps.devtools,
        "print" => caps.print,
        "savePage" => caps.save_as,
        "viewSource" => caps.view_source,
        "pictureInPicture" => caps.pip,
        "toggleReader" => caps.reader,
        _ => true,
    }
}

/// Why a feature is greyed out for an engine (tooltip text), or None if it works.
pub fn unsupported_reason(kind: EngineKind, supported: bool) -> Option<String> {
    (!supported).then(|| format!("Not available in {} tabs yet", kind.label()))
}

/// A tab's rendering engine, as the browser UI sees it.
pub trait Engine {
    fn kind(&self) -> EngineKind;
    fn caps(&self) -> Caps;
    /// The WebView2 webview, for features only WebView2 has (DevTools, print, extensions...).
    fn wv2(&self) -> Option<&WebView> {
        None
    }
    /// The Servo tab, for what only Servo tabs need (pop-up requests, display scale).
    #[cfg(feature = "servo-engine")]
    fn servo(&self) -> Option<&crate::servo_engine::ServoTab> {
        None
    }

    fn load_url(&self, url: &str);
    /// Show an HTML document (error pages); the address stays what the app says it is.
    fn load_html(&self, html: &str);
    fn go_back(&self);
    fn go_forward(&self);
    fn reload(&self);
    fn stop(&self);
    fn can_go_back(&self) -> bool;
    fn can_go_forward(&self) -> bool;
    /// The engine's current address (may differ from `Tab::url` for internal and error pages).
    fn url(&self) -> Option<String>;

    fn set_zoom(&self, zoom: f64);
    fn set_bounds(&self, rect: Rect);
    fn set_visible(&self, visible: bool);
    fn focus(&self);
    /// Move the page into another browser window.
    fn reparent(&self, hwnd: isize);
    /// Page background shown before the first paint (RGBA).
    fn set_background_color(&self, rgba: (u8, u8, u8, u8));
    fn set_theme(&self, theme: wry::Theme);

    /// Run JavaScript in the page; the result is ignored.
    fn eval(&self, js: &str);
    /// Run JavaScript and get its JSON result (or an error text).
    fn eval_with_result(&self, js: &str, done: Box<dyn FnOnce(String) + Send + 'static>);

    /// A PNG picture of the visible page or the whole page (None: it failed).
    fn screenshot(&self, area: crate::screenshot::Area, done: Box<dyn FnOnce(Option<Vec<u8>>)>);
    /// A picture of the visible page `width` px wide as a `data:` URL, for the tab hover card.
    fn thumbnail(&self, width: u32, done: Box<dyn FnOnce(Option<String>)>);
    /// The developer tools window of this page is open.
    fn devtools_open(&self) -> bool {
        false
    }
}

/// WebView2 through wry, plus webview2-com for what wry does not expose (src/wv2.rs).
impl Engine for WebView {
    fn kind(&self) -> EngineKind {
        EngineKind::WebView2
    }
    fn caps(&self) -> Caps {
        Caps::WEBVIEW2
    }
    fn wv2(&self) -> Option<&WebView> {
        Some(self)
    }
    fn load_url(&self, url: &str) {
        let _ = WebView::load_url(self, url);
    }
    fn load_html(&self, html: &str) {
        let _ = WebView::load_html(self, html);
    }
    fn go_back(&self) {
        let _ = WebView::go_back(self);
    }
    fn go_forward(&self) {
        let _ = WebView::go_forward(self);
    }
    fn reload(&self) {
        let _ = WebView::reload(self);
    }
    fn stop(&self) {
        let _ = self.evaluate_script("window.stop()");
    }
    fn can_go_back(&self) -> bool {
        WebView::can_go_back(self).unwrap_or(false)
    }
    fn can_go_forward(&self) -> bool {
        WebView::can_go_forward(self).unwrap_or(false)
    }
    fn url(&self) -> Option<String> {
        WebView::url(self).ok()
    }
    fn set_zoom(&self, zoom: f64) {
        let _ = self.zoom(zoom);
    }
    fn set_bounds(&self, rect: Rect) {
        let _ = WebView::set_bounds(self, rect);
    }
    fn set_visible(&self, visible: bool) {
        let _ = WebView::set_visible(self, visible);
    }
    fn focus(&self) {
        let _ = WebView::focus(self);
    }
    fn reparent(&self, hwnd: isize) {
        use wry::WebViewExtWindows;
        let _ = WebViewExtWindows::reparent(self, hwnd);
    }
    fn set_background_color(&self, rgba: (u8, u8, u8, u8)) {
        let _ = WebView::set_background_color(self, rgba);
    }
    fn set_theme(&self, theme: wry::Theme) {
        use wry::WebViewExtWindows;
        let _ = WebViewExtWindows::set_theme(self, theme);
    }
    fn eval(&self, js: &str) {
        let _ = self.evaluate_script(js);
    }
    fn eval_with_result(&self, js: &str, done: Box<dyn FnOnce(String) + Send + 'static>) {
        let done = std::sync::Mutex::new(Some(done));
        let _ = self.evaluate_script_with_callback(js, move |r| {
            if let Some(f) = done.lock().ok().and_then(|mut d| d.take()) {
                f(r);
            }
        });
    }
    fn screenshot(&self, area: crate::screenshot::Area, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        crate::wv2::capture_page(self, area, done);
    }
    fn thumbnail(&self, width: u32, done: Box<dyn FnOnce(Option<String>)>) {
        // The capture is the whole visible page at device pixels: scaled down here.
        crate::wv2::capture_preview(self, false, move |bytes| {
            done(
                bytes
                    .and_then(|b| image::load_from_memory(&b).ok())
                    .and_then(|img| thumb_data(&img, width)),
            );
        });
    }
    fn devtools_open(&self) -> bool {
        crate::wv2::devtools_window(self).is_some()
    }
}

/// A hover-card picture: the whole page `img` scaled down to `width` px wide (its aspect kept),
/// as a JPEG `data:` URL - a few tens of KB, not a full screenshot.
pub fn thumb_data(img: &image::DynamicImage, width: u32) -> Option<String> {
    Some(format!(
        "data:image/jpeg;base64,{}",
        crate::wv2::base64(&thumb_jpeg(img, width)?)
    ))
}

fn thumb_jpeg(img: &image::DynamicImage, width: u32) -> Option<Vec<u8>> {
    let w = width.clamp(1, img.width().max(1));
    let h = (u64::from(img.height()) * u64::from(w) / u64::from(img.width().max(1))).max(1);
    let small = image::imageops::thumbnail(img, w, u32::try_from(h).ok()?);
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&rgb)
        .ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    #[test]
    fn thumbnails_keep_the_whole_page_width() {
        let page = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1920,
            1080,
            image::Rgba([200, 100, 50, 255]),
        ));
        let bytes = super::thumb_jpeg(&page, 544).unwrap();
        let small = image::load_from_memory(&bytes).unwrap();
        assert_eq!((small.width(), small.height()), (544, 306));
        assert!(bytes.len() < 60_000, "{} bytes", bytes.len());
    }

    #[test]
    fn private_windows_use_webview2() {
        let url = "https://example.com/";
        assert!(super::engine_allowed(
            super::EngineKind::WebView2,
            url,
            true
        ));
        assert!(!super::engine_allowed(super::EngineKind::Servo, url, true));
        assert!(super::engine_allowed(
            super::EngineKind::WebView2,
            "ferrix://settings",
            false
        ));
        // Ferrix's own pages (real form): Servo can draw them, but not in private windows.
        let settings = "http://ferrix.settings/";
        assert_eq!(
            super::engine_allowed(super::EngineKind::Servo, settings, false),
            super::EngineKind::Servo.available()
        );
        assert!(!super::engine_allowed(
            super::EngineKind::Servo,
            settings,
            true
        ));
        assert!(!super::engine_allowed(
            super::EngineKind::Servo,
            "view-source:https://a.b/",
            false
        ));
        assert_eq!(
            super::engine_allowed(super::EngineKind::Servo, url, false),
            super::EngineKind::Servo.available()
        );
    }

    use super::*;

    #[test]
    fn internal_pages_use_servo_unless_turned_off_failed_or_private() {
        let servo = if EngineKind::Servo.available() {
            EngineKind::Servo
        } else {
            EngineKind::WebView2
        };
        assert_eq!(internal_engine(true, false, false), servo);
        assert_eq!(internal_engine(false, false, false), EngineKind::WebView2);
        assert_eq!(internal_engine(true, true, false), EngineKind::WebView2);
        assert_eq!(internal_engine(true, false, true), EngineKind::WebView2);
    }

    #[test]
    fn parse_and_label() {
        assert_eq!(EngineKind::parse("servo"), EngineKind::Servo);
        assert_eq!(EngineKind::parse("Servo"), EngineKind::Servo);
        assert_eq!(EngineKind::parse("webview2"), EngineKind::WebView2);
        assert_eq!(EngineKind::parse("anything"), EngineKind::WebView2);
        assert_eq!(EngineKind::Servo.label(), "Servo");
        assert!(EngineKind::WebView2.available());
        assert_eq!(
            EngineKind::Servo.available(),
            cfg!(feature = "servo-engine")
        );
    }

    #[test]
    fn serde_names() {
        assert_eq!(
            serde_json::to_string(&EngineKind::Servo).unwrap(),
            "\"servo\""
        );
        let k: EngineKind = serde_json::from_str("\"webview2\"").unwrap();
        assert_eq!(k, EngineKind::WebView2);
    }

    #[test]
    fn actions_follow_caps() {
        let none = Caps {
            devtools: false,
            print: false,
            save_as: false,
            view_source: false,
            pip: false,
            reader: false,
            ..Caps::WEBVIEW2
        };
        for a in [
            "devtools",
            "print",
            "savePage",
            "viewSource",
            "pictureInPicture",
            "toggleReader",
        ] {
            assert!(action_supported(a, &Caps::WEBVIEW2), "{a}");
            assert!(!action_supported(a, &none), "{a}");
        }
        assert!(action_supported("reload", &none));
        assert!(action_supported("find", &none));
    }

    #[test]
    fn what_servo_can_open() {
        assert!(engine_can_open(EngineKind::Servo, "https://example.com/"));
        assert!(engine_can_open(
            EngineKind::Servo,
            "http://127.0.0.1:8765/page"
        ));
        // Ferrix's own pages: Servo serves and draws them too.
        assert!(engine_can_open(
            EngineKind::Servo,
            "http://ferrix.settings/"
        ));
        assert!(!engine_can_open(
            EngineKind::Servo,
            "view-source:https://example.com/"
        ));
        assert!(!engine_can_open(EngineKind::Servo, "edge://flags"));
        assert!(engine_can_open(
            EngineKind::WebView2,
            "http://ferrix.settings/"
        ));
    }

    #[test]
    fn reasons() {
        assert_eq!(unsupported_reason(EngineKind::Servo, true), None);
        assert_eq!(
            unsupported_reason(EngineKind::Servo, false).as_deref(),
            Some("Not available in Servo tabs yet")
        );
    }
}
