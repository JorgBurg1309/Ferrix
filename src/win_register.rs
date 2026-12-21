// SPDX-License-Identifier: GPL-3.0-or-later
//! Registering Ferrix with Windows as a web browser (per user, no admin rights needed), so it can
//! be picked as the default browser for http/https links and .html files, and the "make default"
//! button that opens the Windows Default apps page for Ferrix.

/// Name under Clients\StartMenuInternet and RegisteredApplications.
pub const APP_NAME: &str = "Ferrix";
/// The class Windows opens web links and .html files with.
pub const PROG_ID: &str = "FerrixHTML";
/// File types Ferrix offers to open.
pub const FILE_TYPES: &[&str] = &[".htm", ".html", ".shtml", ".xht", ".xhtml", ".svg", ".pdf"];
/// Link types Ferrix offers to open.
pub const URL_TYPES: &[&str] = &["http", "https"];

/// One registry value to write under HKEY_CURRENT_USER. `name` None = the key's default value.
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub key: String,
    pub name: Option<&'static str>,
    pub data: String,
}

fn v(key: String, name: Option<&'static str>, data: impl Into<String>) -> Value {
    Value {
        key,
        name,
        data: data.into(),
    }
}

/// Every value Ferrix needs under HKEY_CURRENT_USER\`base` (normally "Software"; tests use a
/// scratch key) for the program at `exe`.
pub fn entries(base: &str, exe: &str) -> Vec<Value> {
    let icon = format!("\"{exe}\",0");
    let open = format!("\"{exe}\" \"%1\"");
    let class = format!(r"{base}\Classes\{PROG_ID}");
    let client = format!(r"{base}\Clients\StartMenuInternet\{APP_NAME}");
    let caps = format!(r"{client}\Capabilities");
    let mut out = vec![
        v(class.clone(), None, "Ferrix HTML Document"),
        v(
            format!(r"{class}\Application"),
            Some("ApplicationName"),
            APP_NAME,
        ),
        v(
            format!(r"{class}\Application"),
            Some("ApplicationIcon"),
            icon.clone(),
        ),
        v(
            format!(r"{class}\Application"),
            Some("ApplicationDescription"),
            "Browse the web with Ferrix",
        ),
        v(format!(r"{class}\DefaultIcon"), None, icon.clone()),
        v(format!(r"{class}\shell\open\command"), None, open),
        v(client.clone(), None, APP_NAME),
        v(format!(r"{client}\DefaultIcon"), None, icon.clone()),
        v(
            format!(r"{client}\shell\open\command"),
            None,
            format!("\"{exe}\""),
        ),
        v(caps.clone(), Some("ApplicationName"), APP_NAME),
        v(caps.clone(), Some("ApplicationIcon"), icon),
        v(
            caps.clone(),
            Some("ApplicationDescription"),
            "Ferrix is a fast, private web browser.",
        ),
        v(
            format!(r"{caps}\StartMenu"),
            Some("StartMenuInternet"),
            APP_NAME,
        ),
    ];
    for ext in FILE_TYPES {
        out.push(Value {
            key: format!(r"{caps}\FileAssociations"),
            name: Some(ext),
            data: PROG_ID.into(),
        });
    }
    for scheme in URL_TYPES {
        out.push(Value {
            key: format!(r"{caps}\URLAssociations"),
            name: Some(scheme),
            data: PROG_ID.into(),
        });
    }
    // Also let "Open with" list Ferrix for these file types.
    for ext in FILE_TYPES {
        out.push(Value {
            key: format!(r"{base}\Classes\{ext}\OpenWithProgids"),
            name: Some(PROG_ID),
            data: String::new(),
        });
    }
    out.push(v(
        format!(r"{base}\RegisteredApplications"),
        Some(APP_NAME),
        format!(r"Software\Clients\StartMenuInternet\{APP_NAME}\Capabilities"),
    ));
    out
}

/// Keys to delete to unregister (the RegisteredApplications value is removed separately).
pub fn keys_to_remove(base: &str) -> Vec<String> {
    vec![
        format!(r"{base}\Classes\{PROG_ID}"),
        format!(r"{base}\Clients\StartMenuInternet\{APP_NAME}"),
    ]
}

/// The Windows Settings page that lets the user make Ferrix the default (Windows 11 opens the
/// page for Ferrix itself; Windows 10 shows the general Default apps page).
pub fn default_apps_uri() -> String {
    format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}")
}

/// The registry base key: "Software", or the test override in `RB_REG_BASE`.
pub fn base() -> String {
    std::env::var("RB_REG_BASE").unwrap_or_else(|_| "Software".to_string())
}

/// Write the registration for this program. Returns false when something could not be written.
pub fn register() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe = exe.to_string_lossy().into_owned();
    let mut ok = true;
    for e in entries(&base(), &exe) {
        ok &= reg::set(&e.key, e.name, &e.data);
    }
    reg::notify_assoc_changed();
    ok
}

/// Whether the registration exists and points at this program.
pub fn is_registered() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let want = format!("\"{}\" \"%1\"", exe.to_string_lossy());
    reg::get(
        &format!(r"{}\Classes\{PROG_ID}\shell\open\command", base()),
        None,
    )
    .is_some_and(|v| v.eq_ignore_ascii_case(&want))
}

/// Whether Windows opens https links with Ferrix.
pub fn is_default() -> bool {
    let root = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https";
    ["UserChoiceLatest", "UserChoice"]
        .iter()
        .any(|k| reg::get(&format!(r"{root}\{k}"), Some("ProgId")).is_some_and(|p| p == PROG_ID))
}

/// Remove the registration (used by tests and the uninstaller's `--unregister`).
pub fn unregister() {
    let base = base();
    for k in keys_to_remove(&base) {
        reg::delete_tree(&k);
    }
    reg::delete_value(&format!(r"{base}\RegisteredApplications"), APP_NAME);
    for ext in FILE_TYPES {
        reg::delete_value(&format!(r"{base}\Classes\{ext}\OpenWithProgids"), PROG_ID);
    }
    reg::notify_assoc_changed();
}

/// Open the Windows Default apps page.
pub fn open_default_apps() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, w};
    if std::env::var_os("RB_NO_SHELL_OPEN").is_some() {
        eprintln!("[default] would open {}", default_apps_uri());
        return;
    }
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(default_apps_uri()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// Thin wrappers over the registry API (HKEY_CURRENT_USER only).
mod reg {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
        RegSetKeyValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    /// Write a string value; missing keys are created.
    pub fn set(key: &str, name: Option<&str>, data: &str) -> bool {
        let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
        let name_h = name.map(HSTRING::from);
        let name_p = name_h
            .as_ref()
            .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                name_p,
                REG_SZ.0,
                Some(wide.as_ptr().cast()),
                (wide.len() * 2) as u32,
            )
            .is_ok()
        }
    }

    pub fn get(key: &str, name: Option<&str>) -> Option<String> {
        let name_h = name.map(HSTRING::from);
        let name_p = name_h
            .as_ref()
            .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
        let key = HSTRING::from(key);
        unsafe {
            let mut size = 0u32;
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                name_p,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&raw mut size),
            )
            .ok()
            .ok()?;
            let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
            let mut size = (buf.len() * 2) as u32;
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                name_p,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
            .ok()
            .ok()?;
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..len]))
        }
    }

    pub fn delete_tree(key: &str) {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
            let _ = windows::Win32::System::Registry::RegDeleteKeyW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
            );
        }
    }

    pub fn delete_value(key: &str, name: &str) {
        unsafe {
            let _ =
                RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name));
        }
    }

    pub fn notify_assoc_changed() {
        use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(e: &'a [Value], key_end: &str, name: Option<&str>) -> Option<&'a Value> {
        e.iter()
            .find(|v| v.key.ends_with(key_end) && v.name == name)
    }

    #[test]
    fn registration_values() {
        let e = entries("Software", r"C:\Apps\Ferrix\ferrix.exe");
        assert_eq!(
            find(&e, r"Classes\FerrixHTML\shell\open\command", None)
                .unwrap()
                .data,
            r#""C:\Apps\Ferrix\ferrix.exe" "%1""#
        );
        let caps = r"Clients\StartMenuInternet\Ferrix\Capabilities";
        for s in URL_TYPES {
            let v = find(&e, &format!(r"{caps}\URLAssociations"), Some(s)).unwrap();
            assert_eq!(v.data, PROG_ID);
        }
        for ext in [".html", ".htm", ".pdf"] {
            assert_eq!(
                find(&e, &format!(r"{caps}\FileAssociations"), Some(ext))
                    .unwrap()
                    .data,
                PROG_ID
            );
            assert!(
                find(
                    &e,
                    &format!(r"Classes\{ext}\OpenWithProgids"),
                    Some(PROG_ID)
                )
                .is_some()
            );
        }
        let reg = find(&e, "RegisteredApplications", Some("Ferrix")).unwrap();
        assert_eq!(reg.key, r"Software\RegisteredApplications");
        assert_eq!(reg.data, format!(r"Software\{caps}"));
        assert!(e.iter().all(|v| v.key.starts_with(r"Software\")));
        assert!(
            find(&e, caps, Some("ApplicationIcon"))
                .unwrap()
                .data
                .ends_with(",0")
        );
    }

    #[test]
    fn no_vendor_names_and_test_base() {
        let e = entries(r"Software\FerrixTest", "x.exe");
        assert!(e.iter().all(|v| v.key.starts_with(r"Software\FerrixTest\")));
        for v in &e {
            for bad in ["Chrome", "Google", "Edge", "Microsoft"] {
                assert!(!v.data.contains(bad), "{bad} in {v:?}");
            }
        }
        assert_eq!(
            keys_to_remove("Software")[0],
            r"Software\Classes\FerrixHTML"
        );
        assert!(default_apps_uri().starts_with("ms-settings:defaultapps"));
    }
}
