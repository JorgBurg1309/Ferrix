//! Direct WebView2 API access for things wry does not expose
//! (through the `webview2-com` bindings).

use crate::app::UserEvent;
use crate::window::TabId;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_8, ICoreWebView2Settings2};
use webview2_com::{
    IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler, take_pwstr,
};
use windows::core::{BOOL, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub const APP_NAME: &str = "Ferrix";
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

/// Mute or unmute a webview's audio.
pub fn set_muted(webview: &WebView, muted: bool) {
    unsafe {
        if let Ok(w8) = webview.webview().cast::<ICoreWebView2_8>() {
            let _ = w8.SetIsMuted(muted);
        }
    }
}

/// (playing audio, muted) of a webview.
fn audio_state(w8: &ICoreWebView2_8) -> (bool, bool) {
    let (mut playing, mut muted) = (BOOL(0), BOOL(0));
    unsafe {
        let _ = w8.IsDocumentPlayingAudio(&mut playing);
        let _ = w8.IsMuted(&mut muted);
    }
    (playing.as_bool(), muted.as_bool())
}

/// Report audio changes (sound playing / muted) of a tab as `UserEvent::Audio`.
pub fn attach_audio(
    webview: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
) -> windows::core::Result<()> {
    let w8: ICoreWebView2_8 = webview.webview().cast()?;
    let report = move |w8: &ICoreWebView2_8, proxy: &EventLoopProxy<UserEvent>| {
        let (playing, muted) = audio_state(w8);
        let _ = proxy.send_event(UserEvent::Audio {
            tab,
            playing,
            muted,
        });
    };
    let (p1, p2) = (proxy.clone(), proxy);
    let (r1, r2) = (report, report);
    let mut token = 0i64;
    unsafe {
        w8.add_IsDocumentPlayingAudioChanged(
            &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w8) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                    r1(&w8, &p1);
                }
                Ok(())
            })),
            &mut token,
        )?;
        w8.add_IsMutedChanged(
            &IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w8) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                    r2(&w8, &p2);
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// Capture what a webview shows (its visible viewport) as a JPEG (`png = false`) or PNG.
/// `done` runs on the UI thread with the image bytes, or `None` when the capture failed.
pub fn capture_preview(webview: &WebView, png: bool, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::Win32::System::Com::STREAM_SEEK_SET;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
        done(None);
        return;
    };
    let format = if png {
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG
    } else {
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG
    };
    // `done` is called exactly once: by the handler, or here when the call itself fails.
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let in_handler = done.clone();
    let reader = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        let bytes = hr.is_ok().then(|| read_stream(&reader)).flatten();
        if let Some(f) = in_handler.borrow_mut().take() {
            f(bytes);
        }
        Ok(())
    }));
    let started = unsafe { webview.webview().CapturePreview(format, &stream, &handler) };
    if started.is_err()
        && let Some(f) = done.borrow_mut().take()
    {
        f(None);
    }

    fn read_stream(s: &windows::Win32::System::Com::IStream) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        unsafe {
            s.Seek(0, STREAM_SEEK_SET, None).ok()?;
            loop {
                let mut n = 0u32;
                let _ = s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n));
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n as usize]);
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// Standard base64 (with padding), for `data:` URLs.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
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
    fn base64_matches_the_rfc_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (i, o) in cases {
            assert_eq!(base64(i.as_bytes()), o);
        }
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn brands_user_agent() {
        let d = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
        let b = branded_user_agent(d);
        assert!(b.ends_with(&format!("Safari/537.36 Ferrix/{APP_VERSION}")));
        assert!(!b.contains("Edg"));
        // no vendor token: appended once
        let b2 = branded_user_agent("Mozilla/5.0 X");
        assert_eq!(b2, format!("Mozilla/5.0 X Ferrix/{APP_VERSION}"));
        assert_eq!(branded_user_agent(&b2), b2);
    }
}
