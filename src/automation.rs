//! Test automation driver, active only when `RB_SCRIPT=<file>` is set.
//!
//! The script is a list of commands, one per line (`#` comments allowed):
//! - `wait <ms>`            sleep
//! - `chrome <js>`          evaluate JS in the browser UI of the focused window; logs the result
//! - `page <js>`            evaluate JS in the active tab; logs the result
//! - `short <name>`         trigger a keyboard-shortcut command (e.g. `newTab`)
//! - `msg <json>`           inject a browser-UI IPC message
//! - `dump`                 log the browser state as JSON
//! - `shot <name>`          screenshot the window to `shots/<name>.png` (tools/shot.ps1)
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
    Shortcut(String),
    Msg(String),
    Dump,
    Log(String),
    Quit,
}

pub fn log_path() -> PathBuf {
    std::env::var_os("RB_SCRIPT_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("shots/automation.log"))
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
                "shot" => {
                    let out = format!("shots/{arg}.png");
                    let st = std::process::Command::new("powershell")
                        .args([
                            "-NoProfile",
                            "-ExecutionPolicy",
                            "Bypass",
                            "-File",
                            "tools/shot.ps1",
                            "-Out",
                            &out,
                        ])
                        .output();
                    log(&format!(
                        "shot {out}: {}",
                        st.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                            .unwrap_or_else(|e| e.to_string())
                    ));
                    continue;
                }
                "chrome" => Command::Chrome(arg),
                "page" => Command::Page(arg),
                "short" => Command::Shortcut(arg),
                "msg" => Command::Msg(arg),
                "dump" => Command::Dump,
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
