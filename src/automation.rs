// SPDX-License-Identifier: GPL-3.0-or-later
//! Test automation driver, active only when `RB_SCRIPT=<file>` is set.
//!
//! The script is a list of commands, one per line (`#` comments allowed):
//! - `wait <ms>`            sleep
//! - `chrome <js>`          evaluate JS in the browser UI of the focused window; logs the result
//! - `page <js>`            evaluate JS in the active tab; logs the result
//! - `short <name>`         trigger a keyboard-shortcut command (e.g. `newTab`)
//! - `msg <json>`           inject a browser-UI IPC message
//! - `rclick <x> <y>`       right-click the active page at CSS px (real input via DevTools)
//! - `click <x> <y>`        left-click the active page at CSS px (a real user gesture)
//! - `type <text>`         type text into the focused field of the active page (real input)
//! - `key <hex vk>`         (Servo builds) press a key in the active Servo tab, e.g. `key 0D` = Enter
//! - `wheel <x> <y> <n>`    (Servo builds) turn the wheel n notches (negative = down) in a Servo tab
//! - `dump`                 log the browser state as JSON
//! - `movewindow <x> <y>`   move the focused window (logical screen px)
//! - `shot <name>`          screenshot the window to `shots/<name>.png` (tools/shot.ps1)
//! - `screen <name>`        capture the window from the screen (tools/screen.ps1; shows
//!   Mica and the caption buttons, needs an unlocked desktop)
//! - `tool <name>`          run `tools/<name>.ps1` (e.g. `hittest`) and log its output
//! - `mouse to <ms> <js>`   move the real cursor (SendInput) in a straight line over <ms> to
//!   the point the JS returns as `[x, y]` in client CSS px of the focused window's UI (may lie
//!   outside the window); the script goes on at once, so `wait` after it
//! - `mouse down` / `mouse up`  press / release the real left button where the cursor is
//! - `mouse key <hex vk>`   press a real key (e.g. `mouse key 1B` = Escape)
//! - `record <out> <ms> <js>`  record the screen region the JS returns as `[x, y, w, h]` (client
//!   CSS px of the focused window's UI) as a frame sequence `<out>.png`, every ~40 ms for <ms>, in
//!   the background (tools/record.ps1); start it a moment (~700 ms) before what it should catch
//! - `log <text>`           write a marker line to the log
//! - `quit`                 close all windows and exit
//!
//! Output goes to `RB_SCRIPT_LOG` (default `shots/automation.log`). Used to
//! verify features end-to-end when no interactive desktop is available.

use crate::app::UserEvent;
use std::io::Write;
use std::path::PathBuf;
use tao::event_loop::EventLoopProxy;

#[derive(Debug, Clone)]
pub enum Command {
    Chrome(String),
    Page(String),
    /// Evaluate JS in the open popup (menu, tab search, ...).
    Popup(String),
    Shortcut(String),
    Msg(String),
    Dump,
    /// Click the active page at (x, y) CSS px: (right button?, x, y).
    Click(bool, f64, f64),
    /// Type text into the focused element of the active page, as a user would.
    Type(String),
    /// Move the focused window to a logical screen position.
    MoveWindow(f64, f64),
    Log(String),
    /// Move the real cursor over `.0` ms to the client point the JS `.1` returns.
    MouseTo(u64, String),
    /// Record the client region the JS `.2` returns to `.0`.png for `.1` ms.
    Record(String, u64, String),
    /// Paste the active Servo page into the screenshot just taken (Servo builds).
    #[cfg(feature = "servo-engine")]
    OverlayServo(String),
    /// Press and release a key (virtual-key code) in the active Servo tab.
    #[cfg(feature = "servo-engine")]
    Key(u16),
    /// Turn the mouse wheel at CSS px (x, y) in the active Servo tab (notches; negative = down).
    #[cfg(feature = "servo-engine")]
    Wheel(f64, f64, i32),
    /// Act as if the active Servo tab's engine had stopped (tests the fallback page).
    #[cfg(feature = "servo-engine")]
    ServoCrash,
    Quit,
}

pub fn log_path() -> PathBuf {
    std::env::var_os("RB_SCRIPT_LOG")
        .map_or_else(|| PathBuf::from("shots/automation.log"), PathBuf::from)
}

pub fn log(line: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Start the automation thread if `RB_SCRIPT` is set.
pub fn start(proxy: EventLoopProxy<UserEvent>) {
    let Some(script) = std::env::var_os("RB_SCRIPT") else {
        return;
    };
    let text = match std::fs::read_to_string(&script) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[automation] cannot read script: {e}");
            return;
        }
    };
    let _ = std::fs::remove_file(log_path());
    std::thread::spawn(move || {
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
            let arg = arg.trim().to_string();
            let c = match cmd {
                "wait" => {
                    std::thread::sleep(std::time::Duration::from_millis(
                        arg.parse().unwrap_or(500),
                    ));
                    continue;
                }
                "tool" => {
                    // Run tools/<arg>.ps1 against the running browser and log its output.
                    let st = std::process::Command::new("powershell")
                        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                        .arg(format!("tools/{arg}.ps1"))
                        .output();
                    log(&format!(
                        "tool {arg}: {}",
                        st.map_or_else(
                            |e| e.to_string(),
                            |o| String::from_utf8_lossy(&o.stdout).trim().to_string()
                        )
                    ));
                    continue;
                }
                "capture" | "screencap" => {
                    // `capture name`: the window as DWM composes it (Windows Graphics Capture,
                    // tools/wgc), GPU child windows such as Servo's included; no overlay, and the
                    // window does not have to be in front. `capture name title-end`: the window whose
                    // title ends with that (default "Ferrix"; "Ferrix (Private)" for a private one).
                    let (name, title) = arg.split_once(' ').unwrap_or((&arg, "Ferrix"));
                    let out = if name.contains('/') {
                        format!("{name}.png")
                    } else {
                        format!("shots/{name}.png")
                    };
                    // `screencap`: as on screen, popup windows over it included (window in front).
                    let mode = if cmd == "screencap" {
                        "screen"
                    } else {
                        "window"
                    };
                    let st = std::process::Command::new("tools/wgc/target/release/wgc.exe")
                        .args([out.as_str(), title, mode])
                        .output();
                    log(&format!(
                        "capture {out}: {}",
                        st.map_or_else(
                            |e| e.to_string(),
                            |o| String::from_utf8_lossy(&o.stdout).trim().to_string()
                        )
                    ));
                    continue;
                }
                "shot" | "screen" | "screen-inactive" => {
                    // `shot name` → shots/name.png; `shot dir/name` → dir/name.png
                    let out = if arg.contains('/') {
                        format!("{arg}.png")
                    } else {
                        format!("shots/{arg}.png")
                    };
                    let tool = if cmd == "shot" {
                        "tools/shot.ps1"
                    } else {
                        "tools/screen.ps1"
                    };
                    let mut ps = std::process::Command::new("powershell");
                    ps.args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        tool,
                        "-Out",
                        &out,
                    ]);
                    // `screen-inactive`: another window has the focus during the capture.
                    if cmd == "screen-inactive" {
                        ps.arg("-Inactive");
                    }
                    let st = ps.output();
                    log(&format!(
                        "shot {out}: {}",
                        st.map_or_else(
                            |e| e.to_string(),
                            |o| String::from_utf8_lossy(&o.stdout).trim().to_string()
                        )
                    ));
                    #[cfg(feature = "servo-engine")]
                    if cmd == "shot" {
                        let _ = proxy.send_event(UserEvent::Automation(Command::OverlayServo(out)));
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                    }
                    continue;
                }
                "mouse" => {
                    let (op, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                    match op {
                        "down" | "up" => crate::real_input::left(op == "down"),
                        "key" => crate::real_input::key(
                            u16::from_str_radix(rest.trim().trim_start_matches("0x"), 16)
                                .unwrap_or(0),
                        ),
                        "to" => {
                            let (ms, js) = rest.split_once(' ').unwrap_or(("300", rest));
                            let _ = proxy.send_event(UserEvent::Automation(Command::MouseTo(
                                ms.parse().unwrap_or(300),
                                js.to_string(),
                            )));
                        }
                        _ => {}
                    }
                    log(&format!("mouse {arg}"));
                    continue;
                }
                "record" => {
                    let mut it = arg.splitn(3, ' ');
                    let out = it.next().unwrap_or("shots/record").to_string();
                    let ms = it.next().and_then(|m| m.parse().ok()).unwrap_or(1500);
                    Command::Record(out, ms, it.next().unwrap_or("[0,0,600,120]").to_string())
                }
                "chrome" => Command::Chrome(arg),
                "page" => Command::Page(arg),
                "popup" => Command::Popup(arg),
                "short" => Command::Shortcut(arg),
                "msg" => Command::Msg(arg),
                "dump" => Command::Dump,
                #[cfg(feature = "servo-engine")]
                "key" => Command::Key(
                    u16::from_str_radix(arg.trim().trim_start_matches("0x"), 16).unwrap_or(0),
                ),
                #[cfg(feature = "servo-engine")]
                "servocrash" => Command::ServoCrash,
                #[cfg(feature = "servo-engine")]
                "wheel" => {
                    let v: Vec<f64> = arg
                        .split_whitespace()
                        .filter_map(|v| v.parse().ok())
                        .collect();
                    Command::Wheel(
                        v.first().copied().unwrap_or(0.0),
                        v.get(1).copied().unwrap_or(0.0),
                        v.get(2).copied().unwrap_or(-1.0) as i32,
                    )
                }
                "rclick" | "click" => {
                    let mut it = arg
                        .split_whitespace()
                        .map(|v| v.parse::<f64>().unwrap_or(0.0));
                    Command::Click(
                        cmd == "rclick",
                        it.next().unwrap_or(0.0),
                        it.next().unwrap_or(0.0),
                    )
                }
                "movewindow" => {
                    let mut it = arg
                        .split_whitespace()
                        .map(|v| v.parse::<f64>().unwrap_or(0.0));
                    Command::MoveWindow(it.next().unwrap_or(0.0), it.next().unwrap_or(0.0))
                }
                "type" => Command::Type(arg),
                "log" => Command::Log(arg),
                "quit" => Command::Quit,
                other => {
                    log(&format!("unknown command {other}"));
                    continue;
                }
            };
            if proxy.send_event(UserEvent::Automation(c)).is_err() {
                break;
            }
            // Give the event loop a moment to process.
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    });
}
