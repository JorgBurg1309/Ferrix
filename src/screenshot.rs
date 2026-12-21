// SPDX-License-Identifier: GPL-3.0-or-later
//! Page screenshots (visible part or the full page) saved as PNG files in the download folder.
//! The capture itself is a DevTools protocol call (`Page.captureScreenshot`); this module has
//! the parts around it: the request parameters, decoding the answer and the file name.

use serde_json::{Value, json};

/// Tallest full-page capture in CSS pixels; taller pages are cut off (the engine cannot make
/// bigger images and they would be unusable anyway).
pub const MAX_FULL_HEIGHT: f64 = 16_000.0;

/// Which part of the page to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Visible,
    Full,
}

impl Area {
    pub fn from_action(action: &str) -> Option<Area> {
        match action {
            "screenshot" | "screenshotVisible" => Some(Area::Visible),
            "screenshotFull" => Some(Area::Full),
            _ => None,
        }
    }
}

/// `Page.captureScreenshot` parameters for the visible part.
pub fn visible_params() -> String {
    json!({ "format": "png" }).to_string()
}

/// `Page.captureScreenshot` parameters for the whole page, from the answer of
/// `Page.getLayoutMetrics`. None when the answer has no content size.
pub fn full_params(layout_metrics: &str) -> Option<String> {
    let v: Value = serde_json::from_str(layout_metrics).ok()?;
    let size = v.get("cssContentSize").or_else(|| v.get("contentSize"))?;
    let w = size.get("width")?.as_f64()?.ceil();
    let h = size.get("height")?.as_f64()?.ceil().min(MAX_FULL_HEIGHT);
    if w < 1.0 || h < 1.0 {
        return None;
    }
    Some(
        json!({
            "format": "png",
            "captureBeyondViewport": true,
            "clip": { "x": 0, "y": 0, "width": w, "height": h, "scale": 1 },
        })
        .to_string(),
    )
}

/// The PNG bytes from the answer of `Page.captureScreenshot`.
pub fn decode_capture(answer: &str) -> Option<Vec<u8>> {
    let v: Value = serde_json::from_str(answer).ok()?;
    let png = base64_decode(v.get("data")?.as_str()?)?;
    png.starts_with(b"\x89PNG").then_some(png)
}

/// File name for a screenshot taken at the given local time: "Screenshot 2026-12-16 140502.png".
pub fn file_name(year: u16, month: u16, day: u16, hour: u16, minute: u16, second: u16) -> String {
    format!("Screenshot {year:04}-{month:02}-{day:02} {hour:02}{minute:02}{second:02}.png")
}

/// File name for a screenshot taken now (local time).
pub fn file_name_now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    file_name(t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Standard base64 (with or without padding; whitespace ignored). None for invalid input.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let data = match bytes.iter().position(|&b| b == b'=') {
        Some(p) => {
            if bytes[p..].iter().any(|&b| b != b'=') || bytes.len() - p > 2 {
                return None;
            }
            &bytes[..p]
        }
        None => &bytes[..],
    };
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    for chunk in data.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(base64_decode("").unwrap(), b"");
        assert_eq!(base64_decode("Zg==").unwrap(), b"f");
        assert_eq!(base64_decode("Zm8=").unwrap(), b"fo");
        assert_eq!(base64_decode("Zm9v").unwrap(), b"foo");
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode("Zm9v\r\nYmE").unwrap(), b"fooba");
        assert_eq!(base64_decode("+/8=").unwrap(), vec![0xfb, 0xff]);
        assert!(base64_decode("Zm9v!").is_none());
        assert!(base64_decode("Z").is_none());
        assert!(base64_decode("Zg=a").is_none());
    }

    #[test]
    fn capture_answer() {
        // "\x89PNG" in base64.
        let png = decode_capture(r#"{"data":"iVBORw=="}"#).unwrap();
        assert_eq!(png, b"\x89PNG");
        assert!(decode_capture(r#"{"data":"Zm9v"}"#).is_none());
        assert!(decode_capture("{}").is_none());
        assert!(decode_capture("not json").is_none());
    }

    #[test]
    fn full_page_clip() {
        let p = full_params(
            r#"{"cssContentSize":{"x":0,"y":0,"width":1280.4,"height":3000},"contentSize":{"width":2560,"height":6000}}"#,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&p).unwrap();
        assert_eq!(v["clip"]["width"], 1281.0);
        assert_eq!(v["clip"]["height"], 3000.0);
        assert_eq!(v["captureBeyondViewport"], true);
        // Older runtimes only have contentSize; very tall pages are cut off.
        let p = full_params(r#"{"contentSize":{"width":800,"height":90000}}"#).unwrap();
        let v: Value = serde_json::from_str(&p).unwrap();
        assert_eq!(v["clip"]["height"], MAX_FULL_HEIGHT);
        assert!(full_params(r#"{"contentSize":{"width":0,"height":10}}"#).is_none());
        assert!(full_params("{}").is_none());
    }

    #[test]
    fn names_and_actions() {
        assert_eq!(
            file_name(2026, 12, 6, 9, 5, 2),
            "Screenshot 2026-12-06 090502.png"
        );
        assert_eq!(Area::from_action("screenshot"), Some(Area::Visible));
        assert_eq!(Area::from_action("screenshotFull"), Some(Area::Full));
        assert_eq!(Area::from_action("print"), None);
        assert!(visible_params().contains("png"));
    }
}
