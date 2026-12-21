// SPDX-License-Identifier: GPL-3.0-or-later
//! Real mouse and keyboard input through Windows `SendInput`, for end-to-end tests (the
//! automation script's `mouse` command). The input goes through the system like a user's:
//! whatever window is under the cursor, mouse capture and focus all behave as in real use.

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK,
    MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

fn send(inputs: &[INPUT]) {
    // SAFETY: plain input records of the right size.
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn mouse(
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    dx: i32,
    dy: i32,
) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Move the cursor to physical screen pixel (`x`, `y`).
pub fn move_to(x: i32, y: i32) {
    // SAFETY: system metrics queries.
    let (l, t, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    // Absolute coordinates are 0..65535 across the virtual desktop.
    let nx = (f64::from(x - l) * 65535.0 / f64::from(w - 1)).round() as i32;
    let ny = (f64::from(y - t) * 65535.0 / f64::from(h - 1)).round() as i32;
    send(&[mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
    )]);
}

/// Where the cursor is, in physical screen pixels.
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: writes the point.
    let _ = unsafe { GetCursorPos(&raw mut p) };
    (p.x, p.y)
}

/// Move the cursor to (`x`, `y`) in a straight line over `ms` milliseconds, in 8 ms steps,
/// as a hand on a mouse would (every step is a separate move event).
pub fn glide(x: i32, y: i32, ms: u64) {
    let (x0, y0) = cursor();
    let steps = (ms / 8).max(1);
    for i in 1..=steps {
        let f = i as f64 / steps as f64;
        move_to(
            x0 + (f64::from(x - x0) * f).round() as i32,
            y0 + (f64::from(y - y0) * f).round() as i32,
        );
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

/// Press (`down`) or release the left button where the cursor is.
pub fn left(down: bool) {
    let f = if down {
        MOUSEEVENTF_LEFTDOWN
    } else {
        MOUSEEVENTF_LEFTUP
    };
    send(&[mouse(f, 0, 0)]);
}

/// Press and release a key (virtual-key code).
pub fn key(vk: u16) {
    let k = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send(&[k(false), k(true)]);
}
