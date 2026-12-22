// SPDX-License-Identifier: GPL-3.0-or-later
//! Custom window frame.
//!
//! The standard title bar is removed (the browser UI draws the command bar in its place)
//! while keeping the normal window style, so Windows still provides resize borders,
//! the rounded corners and shadow and Aero snap. The **caption buttons** (minimize /
//! maximize / close) are drawn by the browser UI itself (`#winbtns` in ui/shell.html), the
//! full height of the command bar and on its backdrop, so they line up with the toolbar
//! buttons: the window has no `WS_SYSMENU` style, which is what makes DWM draw its own
//! (shorter, differently coloured) buttons. The system menu still opens on a right-click
//! in the command bar (`show_system_menu`).
//!
//! The backdrop is Mica on Windows 11 (`DWMWA_SYSTEMBACKDROP_TYPE`); on older systems the
//! attribute is rejected and the UI paints a solid background instead.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmDefWindowProc, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, CombineRgn, CreateRectRgn, DeleteObject, FillRect, GetStockObject, HBRUSH, HDC,
    RGN_DIFF, ScreenToClient, SetWindowRgn,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClientRect, GetSystemMenu, GetWindowLongW, GetWindowPlacement, GetWindowRect,
    HTCAPTION, HTCLIENT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_BOTTOM, HWND_TOP, IsIconic, IsZoomed,
    NCCALCSIZE_PARAMS, PostMessageW, SM_CXPADDEDBORDER, SM_CYFRAME, STYLESTRUCT, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WINDOWPLACEMENT, WM_ACTIVATE, WM_CLOSE,
    WM_ERASEBKGND, WM_NCCALCSIZE, WM_NCHITTEST, WM_SIZE, WM_STYLECHANGING, WM_SYSCOMMAND,
    WS_CAPTION, WS_SYSMENU,
};
use windows::core::BOOL;

const SUBCLASS_ID: usize = 0xFE_77_1C;

/// Windows "Animation effects" (Settings > Accessibility > Visual effects). `RB_REDUCE_MOTION=1`
/// forces them off (tests).
pub fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    if std::env::var_os("RB_REDUCE_MOTION").is_some_and(|v| v == "1") {
        return false;
    }
    let mut on = BOOL::from(true);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    on.as_bool()
}

/// Install the custom frame on a top-level window. Returns whether Mica is active.
pub fn install(hwnd: HWND, dark: bool, private: bool) -> bool {
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
        // No DWM caption buttons: the UI draws its own (see the module docs). The subclass
        // keeps the style off when the window library changes styles later.
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32 & !WS_SYSMENU.0;
        SetWindowLongW(hwnd, GWL_STYLE, style as i32);
        extend_frame(hwnd);
        set_icons(hwnd);
        let backdrop = DWMSBT_MAINWINDOW;
        // RB_NO_MICA=1 forces the solid fallback (Windows 10 look; also used for
        // screenshots, since PrintWindow cannot capture the Mica backdrop).
        let mica = std::env::var_os("RB_NO_MICA").is_none()
            && DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                std::mem::size_of_val(&backdrop) as u32,
            )
            .is_ok();
        // After the backdrop: the caption color depends on whether Mica is on.
        set_theme(hwnd, dark, private, mica);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        mica
    }
}

/// Sizes (px) of the small icon (title bar, taskbar thumbnail) and the big icon (Alt+Tab,
/// taskbar) at a DPI: what Windows draws them at, so no scaling is needed.
pub fn icon_sizes(dpi: u32) -> (i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{SM_CXICON, SM_CXSMICON};
    unsafe {
        (
            GetSystemMetricsForDpi(SM_CXSMICON, dpi),
            GetSystemMetricsForDpi(SM_CXICON, dpi),
        )
    }
}

/// Give the window the app icon (resource 1, assets/logo/ferrix.ico) at exactly the sizes
/// Windows draws for its current DPI: 16/32 px at 100 %, 20/40 at 125 %, 24/48 at 150 %,
/// 32/64 at 200 % (all in the .ico). Letting Windows scale one fixed size (the old 32 and
/// 256 px icons) made the title-bar, taskbar and Alt+Tab icons blurry or jagged. Called
/// again when the DPI changes (another monitor or scale); the icons it replaces are its own.
pub fn set_icons(hwnd: HWND) {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
        SendMessageW, WM_SETICON,
    };
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let (small, big) = icon_sizes(GetDpiForWindow(hwnd));
        for (which, size) in [(ICON_SMALL, small), (ICON_BIG, big)] {
            // MAKEINTRESOURCE(1)
            let name = windows::core::PCWSTR(1 as _);
            let Ok(icon) = LoadImageW(
                Some(module.into()),
                name,
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            ) else {
                continue;
            };
            let old = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as _));
            }
        }
    }
}

/// The window's restored (not maximized/minimized) outer rectangle, physical px.
pub fn normal_bounds(hwnd: HWND) -> Option<RECT> {
    // The placement of a window snapped to a screen edge is the one from before the snap.
    if unsafe { !IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &raw mut r).ok()? };
        return Some(r);
    }
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(hwnd, &raw mut wp).ok()? };
    Some(wp.rcNormalPosition)
}

/// Move/resize a top-level window to an outer rectangle in physical screen px.
pub fn set_outer_bounds(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// `DWMWA_CAPTION_COLOR` value: DWM's default over Mica, the UI backdrop otherwise.
pub fn caption_colorref(dark: bool, private: bool, mica: bool) -> u32 {
    const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
    if mica {
        DWMWA_COLOR_DEFAULT
    } else {
        backdrop_colorref(dark, private)
    }
}

/// Backdrop color of the window UI (`--bg` in ui/theme.css) as `0x00BBGGRR`.
pub fn backdrop_colorref(dark: bool, private: bool) -> u32 {
    let (r, g, b) = crate::window::backdrop_rgb(dark, private);
    u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r)
}

/// The frame follows the browser theme (dark or light). DWM still paints the band where the
/// standard title bar would be (the top ~30 px) with the caption color, even with the caption
/// removed: over Mica that band must keep the default color, which DWM fills with Mica like
/// the rest of the window; a solid color there showed as a strip of a different shade above
/// the command bar. Without Mica the UI paints `--bg` everywhere, and the band gets the same.
pub fn set_theme(hwnd: HWND, dark: bool, private: bool, mica: bool) {
    let v = BOOL::from(dark || private);
    let color = caption_colorref(dark, private, mica);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const v).cast(),
            std::mem::size_of::<BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&raw const color).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn extend_frame(hwnd: HWND) {
    let m = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const m);
    }
}

fn has_caption(hwnd: HWND) -> bool {
    unsafe { (GetWindowLongW(hwnd, GWL_STYLE) as u32) & WS_CAPTION.0 == WS_CAPTION.0 }
}

/// Height of the (invisible) top resize border in physical pixels.
pub fn resize_border(hwnd: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Clip a child window (the browser-UI webview at client 0,0, `w`×`h` physical px) so
/// it does not cover the caption buttons, and keep it below the page webviews.
pub fn clip_child(child: HWND, w: i32, h: i32, hole: Option<RECT>) {
    unsafe {
        let rgn = CreateRectRgn(0, 0, w.max(1), h.max(1));
        if let Some(r) = hole {
            let cut = CreateRectRgn(r.left.max(0), r.top.max(0), r.right, r.bottom);
            CombineRgn(Some(rgn), Some(rgn), Some(cut), RGN_DIFF);
            let _ = DeleteObject(cut.into());
        }
        // The system owns the region after this call.
        SetWindowRgn(child, Some(rgn), true);
        let _ = SetWindowPos(
            child,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Put a child window below its siblings (without activating it).
pub fn send_to_bottom(child: HWND) {
    unsafe {
        let _ = SetWindowPos(
            child,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Put a child window above its siblings (without activating it).
pub fn bring_to_top(child: HWND) {
    unsafe {
        let _ = SetWindowPos(
            child,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Show the window's system menu (restore/move/size/minimize/maximize/close) at a
/// screen position, as a right-click on a normal title bar does.
pub fn show_system_menu(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let menu = GetSystemMenu(hwnd, false);
        if menu.is_invalid() {
            return;
        }
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            x,
            y,
            None,
            hwnd,
            None,
        );
        if cmd.0 != 0 {
            let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(cmd.0 as usize), LPARAM(0));
        }
    }
}

/// Ask the window to close, exactly like its close button.
pub fn post_close(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Hit-test result for a client point not covered by any child window (only the
/// caption-button strip is uncovered): top resize edge, else title-bar drag area.
pub fn uncovered_hit(y: i32, x: i32, width: i32, border: i32, maximized: bool) -> u32 {
    if !maximized && y < border {
        if x < border {
            HTTOPLEFT
        } else if x >= width - border {
            HTTOPRIGHT
        } else {
            HTTOP
        }
    } else {
        HTCAPTION
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCALCSIZE if wparam.0 != 0 && has_caption(hwnd) => {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let top = params.rgrc[0].top;
                // Standard frame on the left, right and bottom (resize borders)...
                let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                if r.0 != 0 {
                    return r;
                }
                // ...but no title bar. A maximized window hangs over the monitor edge by
                // the border size; the client area keeps covering that strip (DWM places
                // the caption buttons relative to it) and the UI pads its top instead
                // (see `top_inset`).
                params.rgrc[0].top = top;
                LRESULT(0)
            }
            // Keep DWM's caption buttons off whatever style the window library sets.
            WM_STYLECHANGING if wparam.0 as i32 == GWL_STYLE.0 => {
                let s = &mut *(lparam.0 as *mut STYLESTRUCT);
                s.styleNew &= !WS_SYSMENU.0;
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_NCHITTEST if has_caption(hwnd) => {
                let mut lr = LRESULT(0);
                if DwmDefWindowProc(hwnd, msg, wparam, lparam, &raw mut lr).as_bool() {
                    return lr;
                }
                let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                if r.0 as u32 != HTCLIENT {
                    return r;
                }
                let mut pt = POINT {
                    x: i32::from((lparam.0 & 0xFFFF) as i16),
                    y: i32::from(((lparam.0 >> 16) & 0xFFFF) as i16),
                };
                let _ = ScreenToClient(hwnd, &raw mut pt);
                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &raw mut wr);
                LRESULT(uncovered_hit(
                    pt.y,
                    pt.x,
                    wr.right - wr.left,
                    resize_border(hwnd),
                    IsZoomed(hwnd).as_bool(),
                ) as isize)
            }
            // Everything is covered by webviews; paint what may show for a moment (while
            // resizing) black: in a frame extended into the client area black is
            // transparent, so the Mica backdrop shows instead of an opaque white box.
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &raw mut rc).is_ok() {
                    FillRect(
                        HDC(wparam.0 as *mut _),
                        &raw const rc,
                        HBRUSH(GetStockObject(BLACK_BRUSH).0),
                    );
                }
                LRESULT(1)
            }
            // Another monitor or display scale: icons at the new exact sizes.
            windows::Win32::UI::WindowsAndMessaging::WM_DPICHANGED => {
                set_icons(hwnd);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE | WM_SIZE => {
                extend_frame(hwnd);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // COLORREF values are written as 0x00BBGGRR, the way Win32 documents them.
    #[allow(clippy::unreadable_literal)]
    fn caption_color_is_the_theme_backdrop() {
        // ui/theme.css --bg: light #EEEAE5, dark #16191B, private #0E1E22 (COLORREF is BGR)
        assert_eq!(backdrop_colorref(false, false), 0x00E5EAEE);
        assert_eq!(backdrop_colorref(true, false), 0x001B1916);
        assert_eq!(backdrop_colorref(false, true), 0x00221E0E);
        // Over Mica the title-bar band keeps DWM's default (Mica), never a solid color.
        assert_eq!(caption_colorref(true, false, true), 0xFFFF_FFFF);
        assert_eq!(caption_colorref(true, false, false), 0x001B1916);
    }

    #[test]
    fn icon_sizes_follow_the_dpi() {
        // The sizes Windows asks for at 100/125/150/200 %; ferrix.ico has each of them.
        assert_eq!(icon_sizes(96), (16, 32));
        assert_eq!(icon_sizes(120), (20, 40));
        assert_eq!(icon_sizes(144), (24, 48));
        assert_eq!(icon_sizes(192), (32, 64));
    }

    #[test]
    fn hit_test_of_uncovered_area() {
        // top edge resizes unless maximized; corners resize diagonally
        assert_eq!(uncovered_hit(2, 500, 1000, 8, false), HTTOP);
        assert_eq!(uncovered_hit(2, 995, 1000, 8, false), HTTOPRIGHT);
        assert_eq!(uncovered_hit(2, 3, 1000, 8, false), HTTOPLEFT);
        assert_eq!(uncovered_hit(2, 500, 1000, 8, true), HTCAPTION);
        assert_eq!(uncovered_hit(20, 500, 1000, 8, false), HTCAPTION);
    }
}
