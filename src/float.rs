// SPDX-License-Identifier: GPL-3.0-or-later
//! Popups that float over the page (menus, panels, the address bar dropdown, the hover card) in
//! their own window: an owned, borderless top-level window that hosts the popup's webview, opaque,
//! with the corners and the shadow drawn by Windows (DWM).
//!
//! They used to be child webviews of the browser window, transparent around their panel, which
//! drew its own shadow there. A child window cannot blend with a sibling: over a Servo page (its
//! own GPU child window) the transparent margin showed the window backdrop, a dark box around the
//! popup. Only top-level windows get DWM's rounded corners and shadow (Windows 11); on Windows 10
//! the popup is square with a 1px border and the classic drop shadow (CS_DROPSHADOW).

use std::cell::Cell;
use std::num::NonZeroIsize;
use std::ops::Deref;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, GW_OWNER, GetWindow, HWND_TOP,
    IDC_ARROW, LoadCursorW, MA_NOACTIVATE, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    WA_INACTIVE, WM_ACTIVATE, WM_MOUSEACTIVATE, WM_NCACTIVATE, WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;
use wry::WebView;
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};

/// The popup's own window. Destroyed when dropped (after its webview: field order in `Floating`).
pub struct Host {
    hwnd: HWND,
    takes_focus: bool,
}

impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = NonZeroIsize::new(self.hwnd.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: the window lives as long as `self`.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(h))) })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // Popups that leave the keyboard where it is (hover card, address bar dropdown).
            WM_MOUSEACTIVATE
                if windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                ) & WS_EX_NOACTIVATE.0 as isize
                    != 0 =>
            {
                LRESULT(MA_NOACTIVATE as isize)
            }
            // A menu with the keyboard keeps its browser window looking active, as Windows' own
            // menus do; when it closes or another app takes over, the owner gets its real state.
            WM_ACTIVATE => {
                if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
                    let active = (wp.0 & 0xFFFF) as u32 != WA_INACTIVE || lp.0 == owner.0 as isize;
                    SendMessageW(
                        owner,
                        WM_NCACTIVATE,
                        Some(WPARAM(usize::from(active))),
                        None,
                    );
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Windows 11 rounds the popup's corners (DWM); false on Windows 10, where the panel keeps a
/// square border of its own.
pub fn rounded() -> bool {
    static ROUNDED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ROUNDED.get_or_init(|| {
        let h = Host::new(HWND::default(), false);
        h.as_ref().is_some_and(|h| corner_round(h.hwnd))
    })
}

fn corner_round(hwnd: HWND) -> bool {
    let pref = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const pref).cast(),
            size_of_val(&pref) as u32,
        )
        .is_ok()
    }
}

impl Host {
    /// A hidden popup window owned by `owner`; `takes_focus`: it gets the keyboard when shown
    /// (menus, panels), otherwise clicks leave the focus where it is.
    pub fn new(owner: HWND, takes_focus: bool) -> Option<Self> {
        static CLASS: std::sync::Once = std::sync::Once::new();
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            CLASS.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DROPSHADOW,
                    lpfnWndProc: Some(proc),
                    hInstance: inst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("FerrixFloat"),
                    ..Default::default()
                };
                RegisterClassExW(&raw const wc);
            });
            let ex = if takes_focus {
                WS_EX_TOOLWINDOW
            } else {
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
            };
            let hwnd = CreateWindowExW(
                ex,
                w!("FerrixFloat"),
                w!(""),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                (!owner.is_invalid()).then_some(owner),
                None,
                Some(inst.into()),
                None,
            )
            .ok()?;
            corner_round(hwnd);
            Some(Self { hwnd, takes_focus })
        }
    }
}

/// A popup webview in its own window. Derefs to the webview (scripts, focus); place and show it
/// with the methods here, in the browser window's client coordinates.
pub struct Floating {
    view: WebView,
    host: Host,
    owner: HWND,
    /// The panel in the owner's client area, logical px: x, y, width, height.
    rect: Cell<(f64, f64, f64, f64)>,
    scale: Cell<f64>,
}

impl Deref for Floating {
    type Target = WebView;
    fn deref(&self) -> &WebView {
        &self.view
    }
}

impl Floating {
    /// Build the webview with `build` inside a new popup window owned by `owner`.
    pub fn new(
        owner: HWND,
        takes_focus: bool,
        build: impl FnOnce(&Host) -> wry::Result<WebView>,
    ) -> wry::Result<Self> {
        let host = Host::new(owner, takes_focus)
            .ok_or_else(|| wry::Error::Io(std::io::Error::other("popup window")))?;
        let view = build(&host)?;
        // The webview stays visible inside its window, which is what gets shown and hidden: a
        // hidden webview would not lay out or paint until shown (no stale frame when shown).
        let _ = view.set_visible(true);
        Ok(Self {
            view,
            host,
            owner,
            rect: Cell::new((0.0, 0.0, 1.0, 1.0)),
            scale: Cell::new(1.0),
        })
    }

    /// The panel's place in the owner's client area (logical px, `scale` = the owner's scale).
    pub fn place(&self, scale: f64, x: f64, y: f64, w: f64, h: f64) {
        self.rect.set((x, y, w, h));
        self.scale.set(scale);
        let mut origin = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.owner, &raw mut origin);
        }
        let (px, py) = ((x * scale).round() as i32, (y * scale).round() as i32);
        let (pw, ph) = (
            ((w * scale).round() as i32).max(1),
            ((h * scale).round() as i32).max(1),
        );
        unsafe {
            let _ = SetWindowPos(
                self.host.hwnd,
                None,
                origin.x + px,
                origin.y + py,
                pw,
                ph,
                SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
        }
        let _ = self.view.set_bounds(wry::Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(pw as u32, ph as u32).into(),
        });
    }

    /// The panel's place, as last given to `place`.
    pub fn rect(&self) -> (f64, f64, f64, f64) {
        self.rect.get()
    }

    /// Show (on top of the browser window; a popup that takes the keyboard gets it) or hide.
    pub fn set_visible(&self, visible: bool) {
        unsafe {
            if visible {
                if self.host.takes_focus {
                    let _ = SetWindowPos(
                        self.host.hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_SHOWWINDOW
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
                    );
                    let _ = SetForegroundWindow(self.host.hwnd);
                    let _ = self.view.focus();
                } else {
                    let _ = ShowWindow(self.host.hwnd, SW_SHOWNOACTIVATE);
                }
            } else {
                let _ = ShowWindow(self.host.hwnd, SW_HIDE);
            }
        }
    }
}

/// The `<html>` start tag of a floating popup's document: `float` (no transparent margin, no
/// shadow of its own) and `square` where Windows does not round the window (Windows 10).
pub fn mark_document(html: &str) -> String {
    let class = if rounded() { "float" } else { "float square" };
    html.replacen("<html>", &format!(r#"<html class="{class}">"#), 1)
}
