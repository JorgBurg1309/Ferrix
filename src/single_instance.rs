// SPDX-License-Identifier: GPL-3.0-or-later
//! One Ferrix per profile. The first process owns a named pipe; starting Ferrix again (for
//! example by clicking a link in another app) sends the links to that process, which opens them
//! as new tabs, and the new process exits.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// What a second Ferrix process asks the running one to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// What was on the command line: addresses, search words or absolute file paths.
    pub inputs: Vec<String>,
    /// `--private` was given: open a private window.
    #[serde(default)]
    pub private: bool,
}

/// The pipe name for a profile folder (different profiles may run side by side).
pub fn pipe_name(data_dir: &Path) -> String {
    let key = data_dir.to_string_lossy().to_lowercase().replace('/', "\\");
    let key = key.trim_end_matches('\\');
    // FNV-1a: stable across runs and versions (unlike the std hasher).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!(r"\\.\pipe\ferrix-{h:016x}")
}

/// Command-line arguments as inputs to open: flags are dropped, and relative paths of files that
/// exist are made absolute (the running Ferrix has another working folder).
pub fn inputs_from_args(
    args: &[String],
    cwd: &Path,
    exists: impl Fn(&Path) -> bool,
) -> Vec<String> {
    args.iter()
        .filter(|a| !a.starts_with("--") && !a.trim().is_empty())
        .map(|a| {
            let p = Path::new(a.as_str());
            if p.is_relative() && !a.contains("://") && exists(&cwd.join(p)) {
                cwd.join(p).to_string_lossy().into_owned()
            } else {
                a.clone()
            }
        })
        .collect()
}

pub fn encode(r: &Request) -> Vec<u8> {
    serde_json::to_vec(r).unwrap_or_default()
}

/// Biggest request accepted (a few thousand links is plenty).
pub const MAX_REQUEST: usize = 1 << 20;

pub fn decode(bytes: &[u8]) -> Option<Request> {
    if bytes.len() > MAX_REQUEST {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

/// Result of trying to become the running instance.
pub enum Claim {
    /// This process is the first: serve requests from later ones with `serve`.
    First(Server),
    /// Another Ferrix runs and got the request.
    Forwarded,
}

/// The pipe owned by the first process.
pub struct Server {
    name: String,
    /// The first pipe instance (a raw handle value, so the server can move to its thread).
    first: Option<isize>,
}

/// Become the running instance for `data_dir`, or hand `request` to the one that runs.
pub fn claim(data_dir: &Path, request: &Request) -> Claim {
    let name = pipe_name(data_dir);
    match create_pipe(&name, true) {
        Some(h) => Claim::First(Server {
            name,
            first: Some(h.0 as isize),
        }),
        None => {
            // Someone owns the pipe: send the request. If that fails (the other process is just
            // closing), run as a normal instance without a server.
            if send(&name, request) {
                Claim::Forwarded
            } else {
                Claim::First(Server { name, first: None })
            }
        }
    }
}

fn create_pipe(name: &str, first: bool) -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_INBOUND,
    };
    use windows::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    let mut open = PIPE_ACCESS_INBOUND;
    if first {
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let h = unsafe {
        CreateNamedPipeW(
            &windows::core::HSTRING::from(name),
            FILE_FLAGS_AND_ATTRIBUTES(open.0),
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            64 * 1024,
            0,
            None,
        )
    };
    (!h.is_invalid()).then_some(h)
}

/// Write the request to the running instance and let it take the foreground.
fn send(name: &str, request: &Request) -> bool {
    use std::io::Write;
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // The running Ferrix may bring its window to the front (this process was started by the user,
    // so it may pass that right on).
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    for _ in 0..20 {
        match std::fs::OpenOptions::new().write(true).open(name) {
            Ok(mut f) => return f.write_all(&encode(request)).is_ok(),
            // All pipe instances busy: wait a moment.
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    false
}

impl Server {
    /// Wait for requests on a background thread and hand each to `on_request`.
    pub fn serve(mut self, on_request: impl Fn(Request) + Send + 'static) {
        if self.first.is_none() {
            return;
        }
        std::thread::spawn(move || {
            use std::io::Read;
            use std::os::windows::io::FromRawHandle;
            use windows::Win32::System::Pipes::ConnectNamedPipe;
            loop {
                let h = match self.first.take() {
                    Some(h) => windows::Win32::Foundation::HANDLE(h as *mut _),
                    None => match create_pipe(&self.name, false) {
                        Some(h) => h,
                        None => return,
                    },
                };
                // A client that connected before this call is fine too (ERROR_PIPE_CONNECTED).
                let _ = unsafe { ConnectNamedPipe(h, None) };
                // The File owns and closes the handle.
                let mut f = unsafe { std::fs::File::from_raw_handle(h.0) };
                let mut buf = Vec::new();
                let _ = (&mut f).take(MAX_REQUEST as u64 + 1).read_to_end(&mut buf);
                drop(f);
                if let Some(r) = decode(&buf) {
                    on_request(r);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn pipe_name_per_profile() {
        let a = pipe_name(Path::new(r"C:\Users\x\AppData\Local\Ferrix"));
        assert!(a.starts_with(r"\\.\pipe\ferrix-"));
        assert_eq!(a, pipe_name(Path::new(r"c:\users\x\appdata\local\ferrix\")));
        assert_eq!(a, pipe_name(Path::new("C:/Users/x/AppData/Local/Ferrix")));
        assert_ne!(a, pipe_name(Path::new(r"C:\other")));
    }

    #[test]
    fn args_to_inputs() {
        let cwd = PathBuf::from(r"C:\work");
        let exists = |p: &Path| p == Path::new(r"C:\work\page.html");
        let args: Vec<String> = [
            "--private",
            "page.html",
            "missing.html",
            "https://a.test/",
            r"D:\abs\x.html",
            "rust lang",
            " ",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            inputs_from_args(&args, &cwd, exists),
            vec![
                r"C:\work\page.html",
                "missing.html",
                "https://a.test/",
                r"D:\abs\x.html",
                "rust lang"
            ]
        );
    }

    #[test]
    fn request_round_trip() {
        let r = Request {
            inputs: vec!["https://a.test/".into(), "ä b".into()],
            private: true,
        };
        assert_eq!(decode(&encode(&r)), Some(r));
        assert_eq!(
            decode(br#"{"inputs":[]}"#),
            Some(Request {
                inputs: vec![],
                private: false
            })
        );
        assert_eq!(decode(b"junk"), None);
        assert_eq!(decode(&vec![b' '; MAX_REQUEST + 1]), None);
    }
}
