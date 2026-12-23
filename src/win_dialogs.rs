// SPDX-License-Identifier: GPL-3.0-or-later
//! Native Windows dialogs that the web engine does not offer.

use std::path::PathBuf;
use windows::Win32::Foundation::HWND;

/// Ask for a folder with the Windows folder picker. None when cancelled. Tests set
/// `RB_PICK_FOLDER` to answer without a dialog.
pub fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    if let Some(p) = std::env::var_os("RB_PICK_FOLDER") {
        return Some(PathBuf::from(p));
    }
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        let _ = dialog.SetTitle(&windows::core::HSTRING::from(title));
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as _));
        path.map(PathBuf::from)
    }
}

/// Ask for a file to open with the Windows file picker (`<input type=file>` in Servo tabs).
/// `extensions`: allowed extensions without the dot (empty: any file). None when cancelled.
/// Tests set `RB_PICK_FILE` to answer without a dialog.
#[cfg(feature = "servo-engine")]
pub fn pick_file(owner: HWND, extensions: &[String]) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR};
    if let Some(p) = std::env::var_os("RB_PICK_FILE") {
        return Some(PathBuf::from(p));
    }
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)
            .ok()?;
        // Keep the strings alive until Show returns.
        let spec: Vec<String> = extensions
            .iter()
            .map(|e| format!("*.{}", e.trim_start_matches('.')))
            .collect();
        let (name, pattern) = (
            HSTRING::from(format!("Allowed files ({})", spec.join(", "))),
            HSTRING::from(spec.join(";")),
        );
        let (all_name, all) = (HSTRING::from("All files (*.*)"), HSTRING::from("*.*"));
        let mut filters = Vec::new();
        if !spec.is_empty() {
            filters.push(COMDLG_FILTERSPEC {
                pszName: PCWSTR(name.as_ptr()),
                pszSpec: PCWSTR(pattern.as_ptr()),
            });
        }
        filters.push(COMDLG_FILTERSPEC {
            pszName: PCWSTR(all_name.as_ptr()),
            pszSpec: PCWSTR(all.as_ptr()),
        });
        let _ = dialog.SetFileTypes(&filters);
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as _));
        path.map(PathBuf::from)
    }
}

/// A page's `alert()` (no `cancel`) or `confirm()` as a Windows message box titled with the site,
/// so it can't be mistaken for Ferrix's own UI. True for OK. Tests set `RB_DIALOG` to `ok` or
/// `cancel` to answer without a dialog.
#[cfg(feature = "servo-engine")]
pub fn page_message(owner: HWND, site: &str, text: &str, cancel: bool) -> bool {
    message(owner, &format!("{site} says"), text, cancel)
}

/// A Windows message box with OK (and Cancel). True for OK; `RB_DIALOG` as in `page_message`.
pub fn message(owner: HWND, title: &str, text: &str, cancel: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDOK, MB_ICONINFORMATION, MB_OK, MB_OKCANCEL, MessageBoxW,
    };
    use windows::core::HSTRING;
    if let Some(a) = std::env::var_os("RB_DIALOG") {
        return a != "cancel";
    }
    let style = MB_ICONINFORMATION | if cancel { MB_OKCANCEL } else { MB_OK };
    let title = HSTRING::from(title);
    unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), &title, style) == IDOK }
}

/// Ask where to save a file. None when cancelled. Tests set `RB_SAVE_FILE` to answer without a
/// dialog.
pub fn save_file(owner: HWND, name: &str, extension: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::HSTRING;
    if let Some(p) = std::env::var_os("RB_SAVE_FILE") {
        return Some(PathBuf::from(p));
    }
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog.SetOptions(opts | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dialog.SetFileName(&HSTRING::from(name));
        let _ = dialog.SetDefaultExtension(&HSTRING::from(extension));
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as _));
        path.map(PathBuf::from)
    }
}

/// Have Windows check that its user is there (PIN, fingerprint, face); `done` gets the answer on
/// another thread, or why it could not ask. Tests of debug builds set `RB_VERIFY` to `ok` or
/// `cancel`; a release build always asks.
pub fn verify_user(
    owner: HWND,
    message: &str,
    done: impl FnOnce(Result<bool, String>) + Send + 'static,
) {
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult as Answer, UserConsentVerifier,
    };
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    #[cfg(debug_assertions)]
    if let Some(a) = std::env::var_os("RB_VERIFY") {
        return done(Ok(a == "ok"));
    }
    let asked = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .and_then(|f| unsafe {
            f.RequestVerificationForWindowAsync::<windows_future::IAsyncOperation<Answer>>(
                owner,
                &windows::core::HSTRING::from(message),
            )
        });
    std::thread::spawn(move || {
        done(match asked.and_then(|a| a.join()) {
            Ok(Answer::Verified) => Ok(true),
            Ok(Answer::Canceled) => Ok(false),
            Ok(Answer::DeviceNotPresent | Answer::NotConfiguredForUser) => {
                Err("set up a Windows PIN first, in Windows Settings > Accounts".to_string())
            }
            Ok(_) => Err("Windows could not confirm it's you".to_string()),
            Err(e) => Err(e.message()),
        });
    });
}
