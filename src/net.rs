// SPDX-License-Identifier: GPL-3.0-or-later
//! Small HTTP GET client on WinHTTP (system proxy settings and certificate store), for
//! the browser's own requests such as search suggestions. Page loads never use this.

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

/// Largest response body `get` accepts.
const MAX_BODY: usize = 1 << 20;

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn handle(h: *mut core::ffi::c_void, what: &str) -> Result<Handle, String> {
    if h.is_null() {
        Err(format!("{what}: {}", windows::core::Error::from_thread()))
    } else {
        Ok(Handle(h))
    }
}

/// GET `url` (http or https) and return the body of a 200 response.
pub fn get(url: &str, user_agent: &str, timeout_ms: i32) -> Result<Vec<u8>, String> {
    get_up_to(url, user_agent, timeout_ms, MAX_BODY)
}

/// `get` for a file: a body of at most `max` bytes.
pub fn get_up_to(
    url: &str,
    user_agent: &str,
    timeout_ms: i32,
    max: usize,
) -> Result<Vec<u8>, String> {
    let u = url::Url::parse(url).map_err(|e| e.to_string())?;
    let secure = match u.scheme() {
        "https" => true,
        "http" => false,
        s => return Err(format!("unsupported scheme {s}")),
    };
    let host = HSTRING::from(u.host_str().ok_or("no host")?);
    let port = u.port_or_known_default().ok_or("no port")?;
    let path = HSTRING::from(&u[url::Position::BeforePath..]);
    unsafe {
        let session = handle(
            WinHttpOpen(
                &HSTRING::from(user_agent),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "open",
        )?;
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms)
            .map_err(|e| e.to_string())?;
        let conn = handle(WinHttpConnect(session.0, &host, port, 0), "connect")?;
        let flags = if secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let req = handle(
            WinHttpOpenRequest(
                conn.0,
                w!("GET"),
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ),
            "request",
        )?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(|e| e.to_string())?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| e.to_string())?;
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| e.to_string())?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &raw mut avail).map_err(|e| e.to_string())?;
            if avail == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                req.0,
                body[start..].as_mut_ptr().cast(),
                avail,
                &raw mut read,
            )
            .map_err(|e| e.to_string())?;
            body.truncate(start + read as usize);
            if body.len() > max {
                return Err("response too large".into());
            }
        }
        Ok(body)
    }
}
