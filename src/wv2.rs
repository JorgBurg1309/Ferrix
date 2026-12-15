//! Direct WebView2 API access for things wry does not expose
//! (through the `webview2-com` bindings).

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings2;
use webview2_com::take_pwstr;
use windows::core::{Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub const APP_NAME: &str = "RustSurf";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The engine's default user agent of a webview.
pub fn default_user_agent(webview: &WebView) -> Option<String> {
    unsafe {
        let settings = webview.webview().Settings().ok()?;
        let s2: ICoreWebView2Settings2 = settings.cast().ok()?;
        let mut ua = PWSTR::null();
        s2.UserAgent(&mut ua).ok()?;
        Some(take_pwstr(ua))
    }
}

/// Replace the engine vendor's brand token (`Edg/<version>`) with ours.
/// The `Chrome/` and `Safari/` tokens are kept: they describe the rendering engine and
/// many sites need them to serve a working page.
pub fn branded_user_agent(default: &str) -> String {
    let ours = format!("{APP_NAME}/{APP_VERSION}");
    let mut parts: Vec<String> = default
        .split(' ')
        .filter(|p| !p.is_empty())
        .map(|p| {
            if p.starts_with("Edg/") || p.starts_with("EdgA/") || p.starts_with("Edge/") {
                ours.clone()
            } else {
                p.to_string()
            }
        })
        .collect();
    if !parts.contains(&ours) {
        parts.push(ours);
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brands_user_agent() {
        let d = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
        let b = branded_user_agent(d);
        assert!(b.ends_with(&format!("Safari/537.36 RustSurf/{APP_VERSION}")));
        assert!(!b.contains("Edg"));
        // no vendor token: appended once
        let b2 = branded_user_agent("Mozilla/5.0 X");
        assert_eq!(b2, format!("Mozilla/5.0 X RustSurf/{APP_VERSION}"));
        assert_eq!(branded_user_agent(&b2), b2);
    }
}
