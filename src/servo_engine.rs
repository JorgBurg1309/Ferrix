//! Servo as a second, experimental tab engine (phase 3, feature `servo-engine`).
//!
//! - One [`servo::Servo`] for the whole browser (created with the first Servo tab). Servo asks to be
//!   woken from any thread; the waker posts `UserEvent::ServoWake` and the app calls [`spin`].
//! - Every Servo tab draws into its own Win32 child window of the browser window (OpenGL ES via
//!   ANGLE). The child window's procedure turns mouse, wheel, keyboard and IME messages into Servo
//!   input events, and paints the page on WM_PAINT.
//! - Servo reports page changes to a [`Delegate`] per tab, which posts the same `UserEvent`s the
//!   WebView2 tabs post (load started/finished, title, address), so the app handles both alike.
//! - Requests go through the ad blocker (`load_web_resource`).
//! - Ferrix's own pages (`http://ferrix.<page>/`) are served from the binary here, like WebView2's
//!   custom protocol, and talk to the browser over the same message API: `window.ipc.postMessage`
//!   in ui/pages/common.js becomes a request to `/_rb/ipc?m=<message>` that this file answers and
//!   posts as `UserEvent::ContentIpc`; the browser answers with `rbReceive(...)` (`eval`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use euclid::Scale;
use servo::{
    CompositionEvent, CompositionState, CreateNewWebViewRequest, Cursor, DevicePoint,
    EmbedderControl, ImeEvent, InputEvent, JSValue, Key, KeyState, KeyboardEvent, LoadStatus,
    Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent,
    MouseMoveEvent, NavigationRequest, RenderingContext, Servo, ServoBuilder, SimpleDialog, Theme,
    WebResourceLoad, WebView, WebViewBuilder, WebViewDelegate, WebViewPoint, WheelDelta,
    WheelEvent, WheelMode, WindowRenderingContext,
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::UI::Input::Ime::{
    GCS_COMPSTR, GCS_RESULTSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MAPVK_VK_TO_CHAR, MapVirtualKeyW, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_CAPITAL, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
// The window procedure of the Servo surface handles dozens of messages and their constants.
#[allow(clippy::wildcard_imports)]
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::{
    DisplayHandle, RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
    WindowsDisplayHandle,
};

use crate::app::UserEvent;
use crate::engine::{Caps, Engine, EngineKind};
use crate::window::TabId;

surfman::declare_surfman!();

/// The Servo version compiled in (Cargo.toml pins it).
pub const VERSION: &str = "0.6.0";

thread_local! {
    static SERVO: RefCell<Option<Servo>> = const { RefCell::new(None) };
    /// Child window -> its page, for the window procedure.
    static VIEWS: RefCell<HashMap<isize, Rc<View>>> = RefCell::new(HashMap::new());
    /// Dialogs and file pickers pages asked for, with the page's site, until the app answers
    /// them (`answer_controls`) outside Servo's callbacks.
    static CONTROLS: RefCell<Vec<(String, EmbedderControl)>> = const { RefCell::new(Vec::new()) };
    /// Ferrix pages whose document waits for its first data from the app (`answer_page`).
    static PAGE_LOADS: RefCell<HashMap<u64, (String, WebResourceLoad)>> = RefCell::new(HashMap::new());
}

/// Send the document of a Ferrix page Servo asked for (`UserEvent::ServoPageRequest`), with
/// `initial` - the answers to its first requests, JSON - inside it (internal_pages::servo_document).
pub fn answer_page(id: u64, initial: &str) {
    let Some((page, load)) = PAGE_LOADS.with(|p| p.borrow_mut().remove(&id)) else {
        return;
    };
    let url = load.request().url.clone();
    let Some(doc) = crate::internal_pages::servo_document(&page, initial) else {
        return;
    };
    crate::perf::mark_named(&format!("servo page {page} served"));
    let mut headers = wry::http::HeaderMap::new();
    for (k, v) in [
        ("content-type", "text/html; charset=utf-8"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy",
            "frame-ancestors 'none'; default-src 'self' 'unsafe-inline'; img-src * data:",
        ),
        ("cache-control", "no-store"),
    ] {
        headers.insert(k, wry::http::HeaderValue::from_static(v));
    }
    let response = servo::WebResourceResponse::new(url)
        .status_code(wry::http::StatusCode::OK)
        .status_message(b"OK".to_vec())
        .headers(headers);
    let mut intercepted = load.intercept(response);
    intercepted.send_body_data(doc.into_bytes());
    intercepted.finish();
}

/// The title of Servo's own page for a failed load (resources/neterror.html), which Ferrix
/// replaces with its own error page.
const SERVO_NET_ERROR_TITLE: &str = "Error loading page";

/// Answer the dialogs and file pickers Servo pages asked for (`UserEvent::ServoControl`):
/// `alert` / `confirm` as message boxes, `<input type=file>` with the Windows file picker.
/// `prompt()` is not offered yet (it returns null, as when cancelled).
pub fn answer_controls(owner: isize) {
    let owner = HWND(owner as _);
    while let Some((site, control)) = CONTROLS.with(|c| {
        let mut c = c.borrow_mut();
        (!c.is_empty()).then(|| c.remove(0))
    }) {
        match control {
            EmbedderControl::SimpleDialog(SimpleDialog::Alert(d)) => {
                crate::win_dialogs::page_message(owner, &site, d.message(), false);
                d.confirm();
            }
            EmbedderControl::SimpleDialog(SimpleDialog::Confirm(d)) => {
                if crate::win_dialogs::page_message(owner, &site, d.message(), true) {
                    d.confirm();
                } else {
                    d.dismiss();
                }
            }
            EmbedderControl::FilePicker(mut p) => {
                let ext: Vec<String> = p.filter_patterns().iter().map(|f| f.0.clone()).collect();
                match crate::win_dialogs::pick_file(owner, &ext) {
                    Some(path) => {
                        p.select(&[path]);
                        p.submit();
                    }
                    None => p.dismiss(),
                }
            }
            other => {
                eprintln!("[servo] {site}: this dialog is not offered in Servo tabs yet");
                drop(other);
            }
        }
    }
}

static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();
static SHORTCUTS: OnceLock<HashMap<String, String>> = OnceLock::new();

fn post(ev: UserEvent) {
    if let Some(p) = PROXY.get()
        && let Ok(p) = p.lock()
    {
        let _ = p.send_event(ev);
    }
}

/// Servo calls this from its threads when it has work for the UI thread.
struct Waker;

impl servo::EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn servo::EventLoopWaker> {
        Box::new(Waker)
    }
    fn wake(&self) {
        post(UserEvent::ServoWake);
    }
}

/// Let Servo do the work it woke us up for (UI thread).
pub fn spin() {
    let servo = SERVO.with(|s| s.borrow().clone());
    if let Some(s) = servo {
        s.spin_event_loop();
    }
}

/// Stop Servo before the process ends (the event loop exits the process without running
/// thread-local destructors; ending with Servo's threads and GPU work still running left the
/// process hanging). Call after all tabs are closed.
pub fn shutdown() {
    VIEWS.with(|v| v.borrow_mut().clear());
    let servo = SERVO.with(|s| s.borrow_mut().take());
    if let Some(s) = servo {
        let t = std::time::Instant::now();
        // Dropping the last handle tells Servo to exit and waits for it.
        drop(s);
        debug_log!("[servo] shut down in {} ms", t.elapsed().as_millis());
    }
}

/// Create and drop a Direct3D 11 device on a background thread. Servo has to start on the UI
/// thread, and its first rendering context loaded Direct3D and the graphics driver there
/// (about 130 ms in which the browser UI could not finish loading); after this, that part is
/// done before the first Servo tab needs it.
pub fn warm_up_gpu() {
    std::thread::Builder::new()
        .name("gpu-warm-up".into())
        .spawn(|| {
            use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
            use windows::Win32::Graphics::Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
            };
            let t = std::time::Instant::now();
            let mut device = None;
            let ok = unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&raw mut device),
                    None,
                    None,
                )
            }
            .is_ok();
            drop(device);
            crate::perf::mark_named(&format!(
                "gpu warm-up {} in {} ms",
                if ok { "done" } else { "failed" },
                t.elapsed().as_millis()
            ));
        })
        .ok();
}

/// The shared Servo instance (started on first use).
fn servo(proxy: &EventLoopProxy<UserEvent>) -> Servo {
    if let Some(s) = SERVO.with(|s| s.borrow().clone()) {
        return s;
    }
    let _ = PROXY.set(Mutex::new(proxy.clone()));
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    register_class();
    let t = std::time::Instant::now();
    crate::perf::mark_named("servo start");
    let s = ServoBuilder::default()
        .event_loop_waker(Box::new(Waker))
        .build();
    s.setup_logging();
    debug_log!(
        "[servo] engine {VERSION} started in {} ms",
        t.elapsed().as_millis()
    );
    SERVO.with(|slot| *slot.borrow_mut() = Some(s.clone()));
    crate::perf::mark_named("servo started");
    s
}

/// What the window procedure needs to know about a Servo tab's page.
struct View {
    tab: TabId,
    webview: WebView,
    ctx: Rc<WindowRenderingContext>,
    cursor: Cell<Cursor>,
    /// Mouse position in the child window (physical px).
    mouse: Cell<(f32, f32)>,
    tracking: Cell<bool>,
    /// First half of a UTF-16 surrogate pair typed with WM_CHAR.
    high_surrogate: Cell<Option<u16>>,
    /// The last key down was handled as a browser shortcut: drop its WM_CHAR.
    swallow_char: Cell<bool>,
    /// Automation: paste the next painted frame into this screenshot file at (x, y).
    capture: RefCell<Option<(String, i64, i64)>>,
    shared: Rc<Shared>,
}

/// Timer (child window) that shows a page whose content never reported ready (`content_ready`).
const SHOW_TIMER: usize = 1;

/// Page state shared between a tab and its delegate.
struct Shared {
    tab: TabId,
    private: bool,
    hwnd: isize,
    blocker: Arc<crate::blocker::Blocker>,
    /// Pop-up requests of this page waiting for the app to open a tab for them.
    new_webviews: RefCell<Vec<CreateNewWebViewRequest>>,
    url: RefCell<String>,
    /// The address the browser itself asked this tab to load last (`load_url`), which
    /// `request_navigation` lets through even from one of Ferrix's own pages.
    expect: RefCell<Option<String>>,
    /// Servo has painted a frame with the page's content for this tab; until then its window
    /// stays hidden (the browser window's backdrop shows through, in the theme's color), so a new
    /// tab never flashes an empty frame.
    painted: Cell<bool>,
    /// The page has content to show (`content_ready`); frames before it are empty.
    content: Cell<bool>,
    /// Servo has drawn at least one frame (maybe before `content`).
    framed: Cell<bool>,
    /// The browser wants the tab shown (applied at the first frame).
    want_visible: Cell<bool>,
}

impl Shared {
    /// The page has something to show: show the window at its next frame, or now if Servo has
    /// already drawn one (and may not draw another soon).
    fn content_ready(&self) {
        if self.content.replace(true) {
            return;
        }
        if self.framed.get() {
            self.show_first_frame();
            unsafe {
                let _ = InvalidateRect(Some(HWND(self.hwnd as _)), None, false);
            }
        }
    }

    /// Show the window for its first frame with content (if the browser wants it shown).
    fn show_first_frame(&self) {
        if self.painted.replace(true) {
            return;
        }
        crate::perf::mark_named("servo first content frame");
        if self.want_visible.get() {
            unsafe {
                let _ = ShowWindow(HWND(self.hwnd as _), SW_SHOWNA);
            }
        }
    }
}

/// A tab rendered by Servo.
pub struct ServoTab {
    hwnd: HWND,
    webview: WebView,
    ctx: Rc<WindowRenderingContext>,
    shared: Rc<Shared>,
    /// Display scale of the browser window (physical px per logical px).
    scale: Cell<f64>,
}

/// How to start a new Servo tab's page.
pub enum Start<'a> {
    Url(&'a str),
    /// A pop-up asked for by another Servo page (`window.open`, target=_blank).
    Opener(CreateNewWebViewRequest),
}

impl ServoTab {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        parent: isize,
        tab: TabId,
        private: bool,
        start: Start,
        scale: f64,
        dark: bool,
        proxy: &EventLoopProxy<UserEvent>,
        blocker: Arc<crate::blocker::Blocker>,
    ) -> Result<ServoTab, String> {
        let servo = servo(proxy);
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                800,
                600,
                Some(HWND(parent as _)),
                None,
                None,
                None,
            )
        }
        .map_err(|e| format!("child window: {e}"))?;
        let raw_win = Win32WindowHandle::new(
            std::num::NonZeroIsize::new(hwnd.0 as isize).ok_or("null window")?,
        );
        let (dh, wh) = unsafe {
            (
                DisplayHandle::borrow_raw(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                WindowHandle::borrow_raw(RawWindowHandle::Win32(raw_win)),
            )
        };
        let ctx = match WindowRenderingContext::new(dh, wh, PhysicalSize::new(800, 600)) {
            Ok(c) => Rc::new(c),
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(format!("rendering context: {e:?}"));
            }
        };
        let _ = ctx.make_current();
        crate::perf::mark_named("servo context");
        let shared = Rc::new(Shared {
            tab,
            private,
            hwnd: hwnd.0 as isize,
            blocker,
            new_webviews: RefCell::new(Vec::new()),
            url: RefCell::new(String::new()),
            expect: RefCell::new(None),
            painted: Cell::new(false),
            content: Cell::new(false),
            framed: Cell::new(false),
            want_visible: Cell::new(false),
        });
        let delegate = Rc::new(Delegate {
            shared: shared.clone(),
        });
        let builder = match start {
            Start::Url(url) => {
                let mut b = WebViewBuilder::new(&servo, ctx.clone());
                if let Ok(u) = url::Url::parse(url) {
                    b = b.url(u);
                }
                b
            }
            Start::Opener(req) => req.builder(ctx.clone()),
        };
        let webview = builder
            .hidpi_scale_factor(Scale::new(scale as f32))
            .delegate(delegate)
            .build();
        crate::perf::mark_named("servo webview");
        // Servo's dark theme turns the default text light but leaves the page white (unreadable
        // on pages without their own colors), so Servo tabs always ask for the light style.
        let _ = dark;
        webview.notify_theme_change(Theme::Light);
        VIEWS.with(|v| {
            v.borrow_mut().insert(
                hwnd.0 as isize,
                Rc::new(View {
                    tab,
                    webview: webview.clone(),
                    ctx: ctx.clone(),
                    cursor: Cell::new(Cursor::Default),
                    mouse: Cell::new((0.0, 0.0)),
                    tracking: Cell::new(false),
                    high_surrogate: Cell::new(None),
                    swallow_char: Cell::new(false),
                    capture: RefCell::new(None),
                    shared: shared.clone(),
                }),
            )
        });
        Ok(ServoTab {
            hwnd,
            webview,
            ctx,
            shared,
            scale: Cell::new(scale),
        })
    }

    /// The oldest pop-up request of this tab's page, if any.
    pub fn take_new_webview_request(&self) -> Option<CreateNewWebViewRequest> {
        let mut q = self.shared.new_webviews.borrow_mut();
        (!q.is_empty()).then(|| q.remove(0))
    }

    /// The browser window's display scale changed.
    pub fn set_scale(&self, scale: f64) {
        if (self.scale.get() - scale).abs() > f64::EPSILON {
            self.scale.set(scale);
            self.webview
                .set_hidpi_scale_factor(Scale::new(scale as f32));
        }
    }
}

impl Drop for ServoTab {
    fn drop(&mut self) {
        VIEWS.with(|v| v.borrow_mut().remove(&(self.hwnd.0 as isize)));
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Engine for ServoTab {
    fn kind(&self) -> EngineKind {
        EngineKind::Servo
    }
    fn caps(&self) -> Caps {
        Caps::SERVO
    }
    fn servo(&self) -> Option<&ServoTab> {
        Some(self)
    }
    fn load_url(&self, url: &str) {
        match url::Url::parse(url) {
            Ok(u) => {
                *self.shared.expect.borrow_mut() = Some(u.to_string());
                self.webview.load(u);
            }
            Err(e) => eprintln!("[servo] bad address {url}: {e}"),
        }
    }
    fn load_html(&self, html: &str) {
        let data = format!(
            "data:text/html;charset=utf-8;base64,{}",
            crate::wv2::base64(html.as_bytes())
        );
        self.load_url(&data);
    }
    fn go_back(&self) {
        if self.webview.can_go_back() {
            self.webview.go_back(1);
        }
    }
    fn go_forward(&self) {
        if self.webview.can_go_forward() {
            self.webview.go_forward(1);
        }
    }
    fn reload(&self) {
        self.webview.reload();
    }
    fn stop(&self) {
        self.eval("window.stop()");
    }
    fn can_go_back(&self) -> bool {
        self.webview.can_go_back()
    }
    fn can_go_forward(&self) -> bool {
        self.webview.can_go_forward()
    }
    fn url(&self) -> Option<String> {
        self.webview.url().map(|u| u.to_string())
    }
    fn set_zoom(&self, zoom: f64) {
        self.webview.set_page_zoom(zoom as f32);
    }
    fn set_bounds(&self, rect: wry::Rect) {
        let scale = self.scale.get();
        let pos: PhysicalPosition<i32> = rect.position.to_physical(scale);
        let size: PhysicalSize<u32> = rect.size.to_physical(scale);
        let size = PhysicalSize::new(size.width.max(1), size.height.max(1));
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                pos.x,
                pos.y,
                size.width as i32,
                size.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if self.ctx.size() != size {
            self.webview.resize(size);
        }
    }
    fn set_visible(&self, visible: bool) {
        self.shared.want_visible.set(visible);
        if !visible || self.shared.painted.get() {
            unsafe {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
            }
        }
        if visible {
            self.webview.show();
        } else {
            self.webview.hide();
        }
        // Hidden pages run their timers and animations slowly (like WebView2's hidden pages).
        self.webview.set_throttled(!visible);
    }
    fn focus(&self) {
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
        self.webview.focus();
    }
    fn reparent(&self, hwnd: isize) {
        unsafe {
            let _ = SetParent(self.hwnd, Some(HWND(hwnd as _)));
        }
    }
    fn set_background_color(&self, _rgba: (u8, u8, u8, u8)) {}
    fn set_theme(&self, _theme: wry::Theme) {
        // Always light, see `create`.
    }
    fn eval(&self, js: &str) {
        self.webview.evaluate_javascript(js, |_| {});
    }
    fn eval_with_result(&self, js: &str, done: Box<dyn FnOnce(String) + Send + 'static>) {
        self.webview.evaluate_javascript(js, move |r| {
            done(match r {
                Ok(v) => js_to_json(&v).to_string(),
                Err(e) => format!("error: {e:?}"),
            });
        });
    }
    fn screenshot(&self, _area: crate::screenshot::Area, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        // Servo pictures what is on screen (a full-page picture is not offered).
        self.webview.take_screenshot(None, move |r| {
            done(r.ok().and_then(|img| encode(&img, image::ImageFormat::Png)));
        });
    }
    fn thumbnail(&self, done: Box<dyn FnOnce(Option<String>)>) {
        self.webview.take_screenshot(None, move |r| {
            let data = r.ok().and_then(|img| {
                let w = 320u32.min(img.width().max(1));
                let h =
                    (u64::from(img.height()) * u64::from(w) / u64::from(img.width().max(1))) as u32;
                let small = image::imageops::thumbnail(&img, w, h.max(1));
                let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
                let mut out = std::io::Cursor::new(Vec::new());
                rgb.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
                Some(format!(
                    "data:image/jpeg;base64,{}",
                    crate::wv2::base64(&out.into_inner())
                ))
            });
            done(data);
        });
    }
}

impl ServoTab {
    /// Test tool: paste this page's own picture into a window screenshot (`png`) where the page
    /// sits. Window screenshots (PrintWindow) cannot see what the GPU draws in the child window.
    pub fn overlay_into_screenshot(&self, png: String) {
        let (mut child, mut root) = (RECT::default(), RECT::default());
        unsafe {
            let top = GetAncestor(self.hwnd, GA_ROOT);
            if GetWindowRect(self.hwnd, &raw mut child).is_err()
                || GetWindowRect(top, &raw mut root).is_err()
            {
                return;
            }
        }
        let (dx, dy) = (
            i64::from(child.left - root.left),
            i64::from(child.top - root.top),
        );
        // Read the next painted frame from the GL surface (WM_PAINT). Servo's own take_screenshot
        // waits until the page is idle, which busy pages (Wikipedia, news sites) never are.
        if let Some(v) = view(self.hwnd) {
            *v.capture.borrow_mut() = Some((png, dx, dy));
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
}

/// Paste the frame just painted (before `present`) into the screenshot `png` at (dx, dy).
fn overlay_frame(ctx: &WindowRenderingContext, png: &str, dx: i64, dy: i64) {
    let size = ctx.size();
    let rect = servo::DeviceIntRect::from_size(servo::DeviceIntSize::new(
        size.width as i32,
        size.height as i32,
    ));
    let Some(page) = ctx.read_to_image(rect) else {
        crate::automation::log("overlay: no picture of the page");
        return;
    };
    match image::open(png) {
        Ok(shot) => {
            let mut shot = shot.to_rgba8();
            image::imageops::overlay(&mut shot, &page, dx, dy);
            let ok = shot.save(png).is_ok();
            crate::automation::log(&format!("overlay {png}: page at {dx},{dy} saved={ok}"));
        }
        Err(e) => crate::automation::log(&format!("overlay {png}: {e}")),
    }
}

/// Test input (automation): the same window messages a user's mouse and keyboard produce.
impl ServoTab {
    fn post(&self, msg: u32, w: usize, l: isize) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), msg, WPARAM(w), LPARAM(l));
        }
    }

    fn device(&self, x: f64, y: f64) -> isize {
        let s = self.scale.get();
        let (px, py) = (
            (x * s) as i32 as isize & 0xFFFF,
            (y * s) as i32 as isize & 0xFFFF,
        );
        px | (py << 16)
    }

    /// Click at CSS px (x, y).
    pub fn post_click(&self, right: bool, x: f64, y: f64) {
        let l = self.device(x, y);
        let (down, up) = if right {
            (WM_RBUTTONDOWN, WM_RBUTTONUP)
        } else {
            (WM_LBUTTONDOWN, WM_LBUTTONUP)
        };
        self.post(WM_MOUSEMOVE, 0, l);
        self.post(down, 1, l);
        self.post(up, 0, l);
    }

    /// Type text (one WM_CHAR per UTF-16 unit, as the keyboard sends it).
    pub fn post_text(&self, text: &str) {
        for u in text.encode_utf16() {
            self.post(WM_CHAR, u as usize, 1);
        }
    }

    /// Press and release a key (virtual-key code).
    pub fn post_key(&self, vk: u16) {
        let scan = unsafe {
            MapVirtualKeyW(
                u32::from(vk),
                windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VK_TO_VSC,
            )
        } as isize;
        self.post(WM_KEYDOWN, vk as usize, 1 | (scan << 16));
        self.post(WM_KEYUP, vk as usize, 1 | (scan << 16) | (0b11 << 30));
    }

    /// Turn the wheel `notches` (negative = towards the user = scroll down) at CSS px (x, y).
    pub fn post_wheel(&self, x: f64, y: f64, notches: i32) {
        let s = self.scale.get();
        let mut pt = POINT {
            x: (x * s) as i32,
            y: (y * s) as i32,
        };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &raw mut pt);
        }
        let delta = ((notches * 120) as i16 as u16 as usize) << 16;
        let l = (pt.x as isize & 0xFFFF) | ((pt.y as isize & 0xFFFF) << 16);
        self.post(WM_MOUSEWHEEL, delta, l);
    }
}

fn encode(img: &servo::RgbaImage, format: image::ImageFormat) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).ok()?;
    Some(out.into_inner())
}

/// A JavaScript result as JSON (what WebView2's script callbacks return).
fn js_to_json(v: &JSValue) -> serde_json::Value {
    use serde_json::Value;
    match v {
        JSValue::Undefined | JSValue::Null => Value::Null,
        JSValue::Boolean(b) => Value::Bool(*b),
        JSValue::Number(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        JSValue::String(s) => Value::String(s.clone()),
        JSValue::Element(_) | JSValue::ShadowRoot(_) | JSValue::Frame(_) | JSValue::Window(_) => {
            Value::Object(Default::default())
        }
        JSValue::Array(a) => Value::Array(a.iter().map(js_to_json).collect()),
        JSValue::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), js_to_json(v))).collect())
        }
    }
}

/// Servo's reports about one tab's page, turned into the app's events.
struct Delegate {
    shared: Rc<Shared>,
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        let hwnd = HWND(self.shared.hwnd as _);
        if !self.shared.framed.replace(true) {
            // Safety net: a page that never reports content (an empty pop-up) is shown anyway.
            unsafe {
                SetTimer(Some(hwnd), SHOW_TIMER, 400, None);
            }
        }
        if self.shared.content.get() {
            self.shared.show_first_frame();
        }
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
    fn notify_url_changed(&self, _: WebView, url: url::Url) {
        let url = url.to_string();
        self.shared.blocker.set_page(self.shared.tab, &url);
        *self.shared.url.borrow_mut() = url;
        post(UserEvent::EngineChanged {
            tab: self.shared.tab,
        });
    }
    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        if title.as_deref() == Some(SERVO_NET_ERROR_TITLE) {
            // Servo's own error page: read its reason, and let the app show Ferrix's page.
            let tab = self.shared.tab;
            let url = webview.url().map_or_default(|u| u.to_string());
            webview.evaluate_javascript("document.body ? document.body.innerText : ''", move |r| {
                let reason = r
                    .ok()
                    .and_then(|v| js_to_json(&v).as_str().map(str::to_string))
                    .unwrap_or_default();
                post(UserEvent::ServoNetError { tab, url, reason });
            });
            return;
        }
        post(UserEvent::TitleChanged {
            tab: self.shared.tab,
            title: title.unwrap_or_default(),
        });
    }
    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        let tab = self.shared.tab;
        let url = webview.url().map_or_default(|u| u.to_string());
        match status {
            LoadStatus::Started => {
                post(UserEvent::Navigating {
                    tab,
                    url: url.clone(),
                });
                post(UserEvent::PageLoad {
                    tab,
                    started: true,
                    url,
                });
            }
            LoadStatus::Complete => {
                self.shared.content_ready();
                post(UserEvent::PageLoad {
                    tab,
                    started: false,
                    url,
                });
            }
            // A web page may draw its first content from here on; Ferrix's own pages are whole
            // documents with their data inside, shown once complete (a frame later).
            LoadStatus::HeadParsed => {
                if !crate::url_util::is_internal(&url) {
                    self.shared.content_ready();
                }
            }
        }
    }
    fn notify_history_changed(&self, _: WebView, _: Vec<url::Url>, _: usize) {
        post(UserEvent::EngineChanged {
            tab: self.shared.tab,
        });
    }
    fn notify_favicon_changed(&self, webview: WebView) {
        let Some(img) = webview.favicon() else { return };
        let rgba: Option<Vec<u8>> = match img.format {
            servo::PixelFormat::RGBA8 => Some(img.data().to_vec()),
            servo::PixelFormat::BGRA8 => Some(
                img.data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0], p[3]])
                    .collect(),
            ),
            _ => None,
        };
        let png = rgba
            .and_then(|px| image::RgbaImage::from_raw(img.width, img.height, px))
            .and_then(|i| encode(&i, image::ImageFormat::Png));
        if let Some(png) = png {
            post(UserEvent::EngineFavicon {
                tab: self.shared.tab,
                data: format!("data:image/png;base64,{}", crate::wv2::base64(&png)),
            });
        }
    }
    fn notify_cursor_changed(&self, _: WebView, cursor: Cursor) {
        VIEWS.with(|v| {
            if let Some(view) = v.borrow().get(&self.shared.hwnd) {
                view.cursor.set(cursor);
            }
        });
    }
    fn notify_crashed(&self, _: WebView, reason: String, _backtrace: Option<String>) {
        eprintln!("[servo] tab {} crashed: {reason}", self.shared.tab);
        post(UserEvent::EngineCrashed {
            tab: self.shared.tab,
            reason,
        });
    }
    fn request_create_new(&self, _: WebView, request: CreateNewWebViewRequest) {
        self.shared.new_webviews.borrow_mut().push(request);
        post(UserEvent::ServoNewWebView {
            tab: self.shared.tab,
        });
    }
    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        if matches!(
            control,
            EmbedderControl::SimpleDialog(_) | EmbedderControl::FilePicker(_)
        ) {
            let site = url::Url::parse(&self.shared.url.borrow())
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| "This page".into());
            CONTROLS.with(|c| c.borrow_mut().push((site, control)));
            post(UserEvent::ServoControl {
                tab: self.shared.tab,
            });
        }
    }
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        let target = request.url.to_string();
        let expected = self.shared.expect.borrow().as_deref() == Some(target.as_str());
        if expected {
            self.shared.expect.borrow_mut().take();
        }
        // A link on one of Ferrix's own pages to a web page (or to `ferrix://x`, which only the
        // browser resolves): the browser opens it, in the engine that address gets.
        let from_internal = crate::url_util::is_internal(&self.shared.url.borrow());
        if from_internal && !expected && !crate::url_util::is_internal(&target) {
            request.deny();
            post(UserEvent::LeaveInternal {
                tab: self.shared.tab,
                url: crate::url_util::internal_to_real(&target),
            });
        } else {
            request.allow();
        }
    }
    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        if crate::url_util::is_internal(load.request().url.as_str()) {
            serve_internal(&self.shared, load);
            return;
        }
        let req = load.request();
        let kind = resource_kind(&format!("{:?}", req.destination), req.is_for_main_frame);
        let url = req.url.to_string();
        if self
            .shared
            .blocker
            .should_block(self.shared.private, self.shared.tab, &url, kind)
        {
            let resp = servo::WebResourceResponse::new(req.url.clone());
            load.intercept(resp).cancel();
        }
    }
}

/// Answer a request for one of Ferrix's own pages: the page and its assets from the binary (the
/// same handler as WebView2's custom protocol), and `/_rb/ipc` messages from the page in this tab.
fn serve_internal(shared: &Shared, load: WebResourceLoad) {
    let req = load.request();
    // A page's document: the app adds the page's first data (`answer_page`), one hop on this
    // thread instead of a request per message after the page has started.
    if req.is_for_main_frame && matches!(req.url.path(), "/" | "" | "/index.html") {
        let page = req
            .url
            .host_str()
            .and_then(|h| h.strip_prefix("ferrix."))
            .unwrap_or_default()
            .to_string();
        if crate::internal_pages::servo_document(&page, "[]").is_some() {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            PAGE_LOADS.with(|p| p.borrow_mut().insert(id, (page.clone(), load)));
            post(UserEvent::ServoPageRequest {
                tab: shared.tab,
                page,
                id,
            });
            return;
        }
    }
    let (status, headers, body) = if req.url.path() == "/_rb/ipc" {
        // Only the page this tab shows may talk to the browser: a web page can request this
        // address too, but it is never the tab's page while it runs.
        let page = shared.url.borrow().clone();
        let same_page = url::Url::parse(&page).is_ok_and(|p| p.host_str() == req.url.host_str());
        let msg = req
            .url
            .query_pairs()
            .find(|(k, _)| k == "m")
            .map(|(_, v)| v.into_owned());
        match msg {
            Some(body) if same_page && !req.is_for_main_frame => {
                post(UserEvent::ContentIpc {
                    tab: shared.tab,
                    url: page,
                    body,
                });
                (
                    wry::http::StatusCode::NO_CONTENT,
                    wry::http::HeaderMap::new(),
                    Vec::new(),
                )
            }
            _ => {
                eprintln!("[servo] rejected a message from {page} to {}", req.url);
                (
                    wry::http::StatusCode::FORBIDDEN,
                    wry::http::HeaderMap::new(),
                    Vec::new(),
                )
            }
        }
    } else {
        let Ok(request) = wry::http::Request::builder()
            .uri(req.url.as_str())
            .body(Vec::new())
        else {
            return;
        };
        let (parts, body) = crate::internal_pages::handle(request, shared.private).into_parts();
        (parts.status, parts.headers, body.into_owned())
    };
    let response = servo::WebResourceResponse::new(req.url.clone())
        .status_code(status)
        .status_message(status.canonical_reason().unwrap_or("").as_bytes().to_vec())
        .headers(headers);
    let mut intercepted = load.intercept(response);
    if !body.is_empty() {
        intercepted.send_body_data(body);
    }
    intercepted.finish();
}

/// The ad blocker's request type for a Servo request destination (`Destination` as text).
fn resource_kind(destination: &str, main_frame: bool) -> &'static str {
    if main_frame {
        return "document";
    }
    match destination {
        "Script" | "ServiceWorker" | "SharedWorker" | "Worker" | "AudioWorklet"
        | "PaintWorklet" => "script",
        "Style" | "Xslt" => "stylesheet",
        "Image" => "image",
        "Font" => "font",
        "Audio" | "Video" | "Track" => "media",
        "Document" | "Frame" | "IFrame" | "Embed" | "Object" => "subdocument",
        "Report" => "ping",
        _ => "xmlhttprequest",
    }
}

// ---------------------------------------------------------------------------------------------
// The child window: input and painting.

const CLASS: PCWSTR = w!("FerrixServoView");
/// Not in the `windows` crate's WindowsAndMessaging module.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn register_class() {
    unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&raw const wc);
    }
}

fn view(hwnd: HWND) -> Option<Rc<View>> {
    VIEWS.with(|v| v.borrow().get(&(hwnd.0 as isize)).cloned())
}

fn point(lparam: LPARAM) -> (f32, f32) {
    let x = f32::from((lparam.0 & 0xFFFF) as i16);
    let y = f32::from(((lparam.0 >> 16) & 0xFFFF) as i16);
    (x, y)
}

fn device_point(p: (f32, f32)) -> WebViewPoint {
    WebViewPoint::Device(DevicePoint::new(p.0, p.1))
}

fn key_down(vk: i32) -> bool {
    unsafe { GetKeyState(vk) < 0 }
}

fn modifiers() -> Modifiers {
    let mut m = Modifiers::empty();
    if key_down(i32::from(VK_SHIFT.0)) {
        m |= Modifiers::SHIFT;
    }
    if key_down(i32::from(VK_CONTROL.0)) {
        m |= Modifiers::CONTROL;
    }
    if key_down(i32::from(VK_MENU.0)) {
        m |= Modifiers::ALT;
    }
    if key_down(i32::from(VK_LWIN.0)) || key_down(i32::from(VK_RWIN.0)) {
        m |= Modifiers::META;
    }
    if unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0 {
        m |= Modifiers::CAPS_LOCK;
    }
    m
}

fn keyboard(state: KeyState, key: Key, code: &str, repeat: bool) -> InputEvent {
    InputEvent::Keyboard(KeyboardEvent::new_without_event(
        state,
        key,
        code.parse().unwrap_or(servo::Code::Unidentified),
        Location::Standard,
        modifiers(),
        repeat,
        false,
    ))
}

/// A browser shortcut for this key press, if it is one (same table as WebView2 tabs).
fn shortcut(code: &str, key: &str) -> Option<String> {
    let map =
        SHORTCUTS.get_or_init(|| crate::win_keys::shortcut_map(include_str!("../ui/shortcuts.js")));
    let ctrl = key_down(i32::from(VK_CONTROL.0));
    let alt = key_down(i32::from(VK_MENU.0));
    let shift = key_down(i32::from(VK_SHIFT.0));
    map.get(&crate::win_keys::combo(ctrl, alt, shift, code, key))
        .cloned()
}

fn composition(hwnd: HWND, kind: windows::Win32::UI::Input::Ime::IME_COMPOSITION_STRING) -> String {
    unsafe {
        let himc = ImmGetContext(hwnd);
        let bytes = ImmGetCompositionStringW(himc, kind, None, 0);
        let mut buf = vec![0u16; (bytes.max(0) as usize) / 2];
        if !buf.is_empty() {
            ImmGetCompositionStringW(
                himc,
                kind,
                Some(buf.as_mut_ptr().cast()),
                (buf.len() * 2) as u32,
            );
        }
        let _ = ImmReleaseContext(hwnd, himc);
        String::from_utf16_lossy(&buf)
    }
}

fn cursor_id(c: Cursor) -> PCWSTR {
    match c {
        Cursor::Pointer => IDC_HAND,
        Cursor::Text | Cursor::VerticalText => IDC_IBEAM,
        Cursor::Wait => IDC_WAIT,
        Cursor::Progress => IDC_APPSTARTING,
        Cursor::Crosshair => IDC_CROSS,
        Cursor::Move | Cursor::AllScroll => IDC_SIZEALL,
        Cursor::NotAllowed | Cursor::NoDrop => IDC_NO,
        Cursor::EResize | Cursor::WResize | Cursor::EwResize | Cursor::ColResize => IDC_SIZEWE,
        Cursor::NResize | Cursor::SResize | Cursor::NsResize | Cursor::RowResize => IDC_SIZENS,
        Cursor::NeResize | Cursor::SwResize | Cursor::NeswResize => IDC_SIZENESW,
        Cursor::NwResize | Cursor::SeResize | Cursor::NwseResize => IDC_SIZENWSE,
        Cursor::Help => IDC_HELP,
        _ => IDC_ARROW,
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(v) = view(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let send = |ev: InputEvent| {
        v.webview.notify_input_event(ev);
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                BeginPaint(hwnd, &raw mut ps);
            }
            let _ = v.ctx.make_current();
            v.webview.paint();
            if let Some((png, dx, dy)) = v.capture.borrow_mut().take() {
                overlay_frame(&v.ctx, &png, dx, dy);
            }
            v.ctx.present();
            unsafe {
                let _ = EndPaint(hwnd, &raw const ps);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_TIMER if wparam.0 == SHOW_TIMER => {
            unsafe {
                let _ = KillTimer(Some(hwnd), SHOW_TIMER);
            }
            v.shared.show_first_frame();
            return LRESULT(0);
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
            unsafe {
                if let Ok(c) = LoadCursorW(None, cursor_id(v.cursor.get())) {
                    SetCursor(Some(c));
                }
            }
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let p = point(lparam);
            v.mouse.set(p);
            if !v.tracking.get() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&raw mut tme);
                }
                v.tracking.set(true);
            }
            send(InputEvent::MouseMove(MouseMoveEvent::new(device_point(p))));
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            v.tracking.set(false);
            send(InputEvent::MouseLeftViewport(MouseLeftViewportEvent {
                focus_moving_to_another_iframe: false,
            }));
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP
        | WM_MBUTTONUP | WM_LBUTTONDBLCLK => {
            let p = point(lparam);
            v.mouse.set(p);
            let down = matches!(
                msg,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK
            );
            let button = match msg {
                WM_RBUTTONDOWN | WM_RBUTTONUP => MouseButton::Secondary,
                WM_MBUTTONDOWN | WM_MBUTTONUP => MouseButton::Auxiliary,
                _ => MouseButton::Primary,
            };
            unsafe {
                if down {
                    let _ = SetFocus(Some(hwnd));
                    SetCapture(hwnd);
                } else {
                    let _ = ReleaseCapture();
                }
            }
            if down {
                v.webview.focus();
                post(UserEvent::EngineClicked { tab: v.tab });
            }
            let action = if down {
                MouseButtonAction::Down
            } else {
                MouseButtonAction::Up
            };
            send(InputEvent::MouseButton(MouseButtonEvent::new(
                action,
                button,
                device_point(p),
            )));
            return LRESULT(0);
        }
        WM_XBUTTONUP => {
            let name = if (wparam.0 >> 16) & 0xFFFF == 1 {
                "back"
            } else {
                "forward"
            };
            post(UserEvent::EngineShortcut {
                tab: v.tab,
                name: name.into(),
            });
            return LRESULT(1);
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = f64::from(((wparam.0 >> 16) & 0xFFFF) as i16) / 120.0;
            if msg == WM_MOUSEWHEEL && key_down(i32::from(VK_CONTROL.0)) {
                post(UserEvent::EngineShortcut {
                    tab: v.tab,
                    name: if delta > 0.0 { "zoomIn" } else { "zoomOut" }.into(),
                });
                return LRESULT(0);
            }
            // Wheel messages carry screen coordinates.
            let mut pt = POINT {
                x: i32::from((lparam.0 & 0xFFFF) as i16),
                y: i32::from(((lparam.0 >> 16) & 0xFFFF) as i16),
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &raw mut pt);
            }
            // Three lines of ~38 px per notch, like other browsers on Windows.
            let px = delta * 3.0 * 38.0;
            let (x, y) = if msg == WM_MOUSEWHEEL {
                (0.0, px)
            } else {
                (-px, 0.0)
            };
            send(InputEvent::Wheel(WheelEvent::new(
                WheelDelta {
                    x,
                    y,
                    z: 0.0,
                    mode: WheelMode::DeltaPixel,
                },
                device_point((pt.x as f32, pt.y as f32)),
            )));
            return LRESULT(0);
        }
        WM_SETFOCUS => {
            v.webview.focus();
            return LRESULT(0);
        }
        WM_KILLFOCUS => {
            v.webview.blur();
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let vk = wparam.0 as u16;
            let extended = (lparam.0 >> 24) & 1 == 1;
            let repeat = (lparam.0 >> 30) & 1 == 1;
            let code = crate::win_keys::code_name(vk, extended);
            let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
            let named = crate::win_keys::named_key(vk);
            // The character this key types without Shift (for Ctrl/Alt combinations).
            let plain = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0x7FFF;
            let ctrl_or_alt = key_down(i32::from(VK_CONTROL.0)) || key_down(i32::from(VK_MENU.0));
            let altgr = key_down(i32::from(VK_CONTROL.0)) && key_down(i32::from(VK_MENU.0));
            let key_text: Option<String> = named.map(str::to_string).or_else(|| {
                (ctrl_or_alt && !altgr && plain != 0)
                    .then(|| char::from_u32(plain).map(|c| c.to_lowercase().to_string()))
                    .flatten()
            });
            if down {
                if let Some(k) = &key_text
                    && let Some(name) = shortcut(&code, k)
                {
                    v.swallow_char.set(true);
                    post(UserEvent::EngineShortcut { tab: v.tab, name });
                    return LRESULT(0);
                }
                if vk == 0x1B {
                    // Escape also closes the find bar / leaves full screen, as in WebView2 tabs.
                    post(UserEvent::EngineShortcut {
                        tab: v.tab,
                        name: "escape".into(),
                    });
                }
            }
            v.swallow_char.set(false);
            // Keys that type a character are sent from WM_CHAR (which knows the keyboard layout).
            if let Some(k) = key_text {
                let key = match named {
                    Some(n) => n.parse().map_or(Key::Character(k), Key::Named),
                    None => Key::Character(k),
                };
                let state = if down { KeyState::Down } else { KeyState::Up };
                send(keyboard(state, key, &code, repeat));
            }
            if matches!(msg, WM_SYSKEYDOWN | WM_SYSKEYUP) {
                // Keep Alt+F4 and the window menu working.
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            return LRESULT(0);
        }
        WM_CHAR | WM_SYSCHAR => {
            if v.swallow_char.replace(false) {
                return LRESULT(0);
            }
            let unit = wparam.0 as u16;
            if (0xD800..0xDC00).contains(&unit) {
                v.high_surrogate.set(Some(unit));
                return LRESULT(0);
            }
            let units: Vec<u16> = match v.high_surrogate.take() {
                Some(h) => vec![h, unit],
                None => vec![unit],
            };
            let text = String::from_utf16_lossy(&units);
            // Control characters (Enter, Tab, Backspace, Ctrl+letter) were sent as key downs.
            if text.chars().all(char::is_control) {
                return LRESULT(0);
            }
            let scan = ((lparam.0 >> 16) & 0xFF) as u32;
            let vk = unsafe {
                MapVirtualKeyW(
                    scan,
                    windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VSC_TO_VK,
                )
            } as u16;
            let code = crate::win_keys::code_name(vk, false);
            send(keyboard(
                KeyState::Down,
                Key::Character(text.clone()),
                &code,
                false,
            ));
            send(keyboard(KeyState::Up, Key::Character(text), &code, false));
            return LRESULT(0);
        }
        WM_IME_STARTCOMPOSITION => {
            send(InputEvent::Ime(ImeEvent::Composition(CompositionEvent {
                state: CompositionState::Start,
                data: String::new(),
            })));
            // Let Windows draw the composition window.
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            if flags & GCS_RESULTSTR.0 != 0 {
                let data = composition(hwnd, GCS_RESULTSTR);
                send(InputEvent::Ime(ImeEvent::Composition(CompositionEvent {
                    state: CompositionState::End,
                    data,
                })));
                // Handled: no WM_CHAR copies of the result.
                return LRESULT(0);
            }
            if flags & GCS_COMPSTR.0 != 0 {
                let data = composition(hwnd, GCS_COMPSTR);
                send(InputEvent::Ime(ImeEvent::Composition(CompositionEvent {
                    state: CompositionState::Update,
                    data,
                })));
            }
        }
        WM_IME_ENDCOMPOSITION => {
            send(InputEvent::Ime(ImeEvent::Dismissed));
        }
        WM_SIZE => {
            let mut r = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &raw mut r);
            }
            let size = PhysicalSize::new(
                (r.right - r.left).max(1) as u32,
                (r.bottom - r.top).max(1) as u32,
            );
            if v.ctx.size() != size {
                v.webview.resize(size);
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_kinds() {
        assert_eq!(resource_kind("Script", false), "script");
        assert_eq!(resource_kind("Image", false), "image");
        assert_eq!(resource_kind("Document", true), "document");
        assert_eq!(resource_kind("IFrame", false), "subdocument");
        assert_eq!(resource_kind("None", false), "xmlhttprequest");
    }

    #[test]
    fn js_values_as_json() {
        let mut o = HashMap::new();
        o.insert("a".to_string(), JSValue::Number(1.0));
        let v = JSValue::Array(vec![
            JSValue::String("x".into()),
            JSValue::Boolean(true),
            JSValue::Null,
            JSValue::Object(o),
        ]);
        assert_eq!(js_to_json(&v).to_string(), r#"["x",true,null,{"a":1.0}]"#);
    }
}
