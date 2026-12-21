// SPDX-License-Identifier: GPL-3.0-or-later
//! Servo as a second engine on Android (feature `servo`): one Servo instance on the app's main
//! thread, one WebView per tab drawing into that tab's SurfaceView (an `ANativeWindow`).
//! Kotlin calls the `servo_*` functions in lib.rs on the main thread; Servo's threads wake it
//! through `ServoHost::wake`, which posts `servo_spin` to the main looper.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use dpi::PhysicalSize;
use euclid::Scale;
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle,
};
use servo::{
    DevicePoint, EmbedderControl, InputEvent, Key, KeyState, KeyboardEvent, LoadStatus, Location,
    Modifiers, NavigationRequest, RenderingContext, Servo, ServoBuilder, TouchEvent,
    TouchEventType, TouchId, TouchPointerType, WebResourceLoad, WebView, WebViewBuilder,
    WebViewDelegate, WebViewPoint, WindowRenderingContext,
};

use crate::{Core, ServoHost, ServoState};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

/// A line in logcat (tag "ferrix-servo"), as stderr goes nowhere on Android.
pub fn log(msg: &str) {
    if let Ok(text) = std::ffi::CString::new(msg) {
        // Safety: valid C strings; 4 = ANDROID_LOG_INFO.
        unsafe { __android_log_write(4, c"ferrix-servo".as_ptr(), text.as_ptr()) };
    }
}

static HOST: OnceLock<(Arc<dyn ServoHost>, Arc<Core>)> = OnceLock::new();

thread_local! {
    static SERVO: RefCell<Option<Servo>> = const { RefCell::new(None) };
    static VIEWS: RefCell<HashMap<u64, Rc<View>>> = RefCell::new(HashMap::new());
}

struct View {
    webview: WebView,
    ctx: Rc<WindowRenderingContext>,
}

struct Waker;

impl servo::EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn servo::EventLoopWaker> {
        Box::new(Waker)
    }
    fn wake(&self) {
        if let Some((host, _)) = HOST.get() {
            host.wake();
        }
    }
}

pub fn init(host: Arc<dyn ServoHost>, core: Arc<Core>) {
    let _ = HOST.set((host, core));
}

fn servo() -> Option<Servo> {
    if let Some(s) = SERVO.with(|s| s.borrow().clone()) {
        return Some(s);
    }
    HOST.get()?;
    let s = ServoBuilder::default().event_loop_waker(Box::new(Waker)).build();
    s.setup_logging();
    SERVO.with(|slot| *slot.borrow_mut() = Some(s.clone()));
    Some(s)
}

pub fn spin() {
    if let Some(s) = SERVO.with(|s| s.borrow().clone()) {
        s.spin_event_loop();
    }
}

fn view(tab: u64) -> Option<Rc<View>> {
    VIEWS.with(|v| v.borrow().get(&tab).cloned())
}

/// Starts Servo in `window` (an `ANativeWindow*` the caller keeps until `close`) at `url`.
pub fn open(tab: u64, window: u64, width: u32, height: u32, scale: f32, url: &str) -> bool {
    close(tab);
    let (Some(servo), Some(window)) = (servo(), NonNull::new(window as *mut std::ffi::c_void)) else {
        return false;
    };
    let size = PhysicalSize::new(width.max(1), height.max(1));
    // Safety: the window stays valid until `close`, the caller's contract.
    let (dh, wh) = unsafe {
        (
            DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new())),
            WindowHandle::borrow_raw(RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(window))),
        )
    };
    let ctx = match WindowRenderingContext::new(dh, wh, size) {
        Ok(c) => Rc::new(c),
        Err(e) => {
            log(&format!("rendering context: {e:?}"));
            return false;
        }
    };
    let _ = ctx.make_current();
    let mut builder = WebViewBuilder::new(&servo, ctx.clone());
    if let Ok(u) = url::Url::parse(url) {
        builder = builder.url(u);
    }
    let webview = builder
        .hidpi_scale_factor(Scale::new(scale))
        .delegate(Rc::new(Delegate { tab }))
        .build();
    webview.show();
    webview.focus();
    VIEWS.with(|v| v.borrow_mut().insert(tab, Rc::new(View { webview, ctx })));
    true
}

pub fn resize(tab: u64, width: u32, height: u32) {
    if let Some(v) = view(tab) {
        v.webview.resize(PhysicalSize::new(width.max(1), height.max(1)));
    }
}

/// Drops the tab's WebView and rendering context (before its surface goes away).
pub fn close(tab: u64) {
    let v = VIEWS.with(|v| v.borrow_mut().remove(&tab));
    drop(v);
}

pub fn load(tab: u64, url: &str) {
    if let (Some(v), Ok(u)) = (view(tab), url::Url::parse(url)) {
        v.webview.load(u);
    }
}

pub fn back(tab: u64) {
    if let Some(v) = view(tab) {
        v.webview.go_back(1);
    }
}

pub fn forward(tab: u64) {
    if let Some(v) = view(tab) {
        v.webview.go_forward(1);
    }
}

pub fn reload(tab: u64) {
    if let Some(v) = view(tab) {
        v.webview.reload();
    }
}

/// A touch point in surface pixels; `kind` 0 down, 1 move, 2 up, 3 cancel.
pub fn touch(tab: u64, kind: u8, id: i32, x: f32, y: f32) {
    let Some(v) = view(tab) else { return };
    let event_type = match kind {
        0 => TouchEventType::Down,
        1 => TouchEventType::Move,
        2 => TouchEventType::Up,
        _ => TouchEventType::Cancel,
    };
    let point = WebViewPoint::Device(DevicePoint::new(x, y));
    v.webview.notify_input_event(InputEvent::Touch(TouchEvent::new(
        event_type,
        TouchId(id),
        point,
        TouchPointerType::Touch,
    )));
}

/// Typed text (from the soft keyboard), as key presses like the desktop's WM_CHAR.
pub fn text(tab: u64, text: &str) {
    let Some(v) = view(tab) else { return };
    for c in text.chars() {
        for state in [KeyState::Down, KeyState::Up] {
            v.webview.notify_input_event(keyboard(state, Key::Character(c.to_string())));
        }
    }
}

/// A named key ("Backspace", "Enter", "ArrowLeft"…).
pub fn key(tab: u64, name: &str) {
    let Some(v) = view(tab) else { return };
    let Ok(named) = name.parse() else { return };
    for state in [KeyState::Down, KeyState::Up] {
        v.webview.notify_input_event(keyboard(state, Key::Named(named)));
    }
}

fn keyboard(state: KeyState, key: Key) -> InputEvent {
    InputEvent::Keyboard(KeyboardEvent::new_without_event(
        state,
        key,
        servo::Code::Unidentified,
        Location::Standard,
        Modifiers::empty(),
        false,
        false,
    ))
}

/// What the app shows for a tab: address, title, loading, history.
fn report(tab: u64, webview: &WebView, loading: Option<bool>) {
    let Some((host, core)) = HOST.get() else { return };
    host.changed(
        tab,
        ServoState {
            url: webview.url().map(|u| u.to_string()).unwrap_or_default(),
            title: webview.page_title().unwrap_or_default(),
            loading: loading.unwrap_or(false),
            loading_known: loading.is_some(),
            can_back: webview.can_go_back(),
            can_forward: webview.can_go_forward(),
            blocked: core.blocked_count(tab),
        },
    );
}

struct Delegate {
    tab: u64,
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        if let Some(v) = view(self.tab) {
            let _ = v.ctx.make_current();
            v.webview.paint();
            v.ctx.present();
        }
    }
    fn notify_url_changed(&self, webview: WebView, url: url::Url) {
        if let Some((_, core)) = HOST.get() {
            core.set_page(self.tab, url.to_string());
        }
        report(self.tab, &webview, None);
    }
    fn notify_page_title_changed(&self, webview: WebView, _: Option<String>) {
        report(self.tab, &webview, None);
    }
    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        report(self.tab, &webview, Some(!matches!(status, LoadStatus::Complete)));
    }
    fn notify_history_changed(&self, webview: WebView, _: Vec<url::Url>, _: usize) {
        report(self.tab, &webview, None);
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        log(&format!("tab {} crashed: {reason}", self.tab));
    }
    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        if let (EmbedderControl::InputMethod(im), Some((host, _))) = (control, HOST.get()) {
            // The field's type, so the keyboard fits it and never learns passwords.
            host.keyboard(self.tab, format!("{:?}", im.input_method_type()).to_lowercase());
        }
    }
    fn hide_embedder_control(&self, _: WebView, _: servo::EmbedderControlId) {
        if let Some((host, _)) = HOST.get() {
            host.keyboard(self.tab, String::new());
        }
    }
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        request.allow();
    }
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let Some((_, core)) = HOST.get() else { return };
        let req = load.request();
        if req.is_for_main_frame {
            core.set_page(self.tab, req.url.to_string());
            return;
        }
        let kind = resource_kind(&format!("{:?}", req.destination));
        if core.should_block(false, self.tab, req.url.to_string(), kind.into()) {
            let resp = servo::WebResourceResponse::new(req.url.clone());
            load.intercept(resp).cancel();
            // The menu's "Bead: N blocked" follows.
            report(self.tab, &webview, None);
        }
    }
}

/// The ad blocker's request type for a Servo request destination (as on the desktop).
fn resource_kind(destination: &str) -> &'static str {
    match destination {
        "Script" | "ServiceWorker" | "SharedWorker" | "Worker" | "AudioWorklet" | "PaintWorklet" => "script",
        "Style" | "Xslt" => "stylesheet",
        "Image" => "image",
        "Font" => "font",
        "Audio" | "Video" | "Track" => "media",
        "Document" | "Frame" | "IFrame" | "Embed" | "Object" => "subdocument",
        "Report" => "ping",
        _ => "xmlhttprequest",
    }
}
