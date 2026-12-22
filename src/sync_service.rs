// SPDX-License-Identifier: GPL-3.0-or-later
//! Device sync on Windows: the shared sync hub (ferrix-core) with this app's parts around it:
//! the device key kept with DPAPI, events into the app's event loop, the listener (started only
//! once sync is used, so Windows Firewall asks nobody who does not sync), discovery over mDNS
//! (`_ferrix-sync._tcp`) and the pairing QR code.

use crate::app::UserEvent;
use ferrix_core::storage::Storage;
use ferrix_core::sync::engine::SentTab;
use ferrix_core::sync::hub::{Events, Hub, PORT, SyncedSettings};
use ferrix_core::sync::wire::Identity;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tao::event_loop::EventLoopProxy;

pub const SERVICE: &str = "_ferrix-sync._tcp.local.";
const KEY_FILE: &str = "sync-key.bin";

/// What the hub tells the app (handled on the UI thread).
#[derive(Debug)]
pub enum SyncEvent {
    Changed { doc: String, bytes: Vec<u8> },
    Settings(SyncedSettings),
    Tab { from: String, url: String, title: String },
    Status,
    Pairing { code: String, peer: String },
}

struct ToApp(Mutex<EventLoopProxy<UserEvent>>);

impl ToApp {
    fn post(&self, ev: SyncEvent) {
        if let Ok(p) = self.0.lock() {
            let _ = p.send_event(UserEvent::Sync(ev));
        }
    }
}

impl Events for ToApp {
    fn changed(&self, doc: &str, bytes: &[u8]) {
        self.post(SyncEvent::Changed { doc: doc.into(), bytes: bytes.to_vec() });
    }
    fn settings(&self, settings: &SyncedSettings) {
        self.post(SyncEvent::Settings(settings.clone()));
    }
    fn tab_received(&self, from: &str, tab: &SentTab) {
        self.post(SyncEvent::Tab { from: from.into(), url: tab.url.clone(), title: tab.title.clone() });
    }
    fn status(&self) {
        self.post(SyncEvent::Status);
    }
    fn pairing(&self, code: &str, peer: &str) {
        self.post(SyncEvent::Pairing { code: code.into(), peer: peer.into() });
    }
}

pub struct SyncService {
    pub hub: Hub,
    port: Option<u16>,
    mdns: Option<mdns_sd::ServiceDaemon>,
    /// A pairing waiting for the user: the code and the other device's name.
    pub pairing: Option<(String, String)>,
}

impl SyncService {
    pub fn start(data_dir: &Path, proxy: EventLoopProxy<UserEvent>) -> SyncService {
        let identity = load_identity(data_dir);
        let name = std::env::var("COMPUTERNAME").map_or_else(|_| "Windows PC".into(), |n| title_case(&n));
        let hub = Hub::new(Storage::on_disk(data_dir), identity, &name, "windows", Arc::new(ToApp(Mutex::new(proxy))));
        let mut s = SyncService { hub, port: None, mdns: None, pairing: None };
        if !s.hub.devices().is_empty() {
            s.ensure_listening();
            s.hub.sync_now();
        }
        s
    }

    /// Listens and announces this PC (once sync is used: a device is paired or being paired).
    pub fn ensure_listening(&mut self) {
        if self.port.is_some() {
            return;
        }
        // RB_SYNC_LOCAL=1 (tests): only this PC and its emulators, no firewall question.
        let ip = if std::env::var_os("RB_SYNC_LOCAL").is_some() { std::net::Ipv4Addr::LOCALHOST } else { std::net::Ipv4Addr::UNSPECIFIED };
        match self.hub.listen_on(ip, PORT) {
            Ok(port) => {
                self.port = Some(port);
                self.mdns = self.announce(port);
            }
            Err(e) => eprintln!("[sync] cannot listen: {e}"),
        }
    }

    /// Registers this PC with mDNS and keeps paired devices' addresses up to date from what it finds.
    fn announce(&self, port: u16) -> Option<mdns_sd::ServiceDaemon> {
        let daemon = mdns_sd::ServiceDaemon::new().ok()?;
        let id = self.hub.id();
        let ips: Vec<std::net::IpAddr> = local_ips().into_iter().map(std::net::IpAddr::V4).collect();
        let instance = format!("ferrix-{}", &id[..12]);
        let info = mdns_sd::ServiceInfo::new(SERVICE, &instance, &format!("{instance}.local."), &ips[..], port, &[("id", id.as_str())][..]).ok()?;
        if let Err(e) = daemon.register(info) {
            eprintln!("[sync] mDNS: {e}");
        }
        if let Ok(rx) = daemon.browse(SERVICE) {
            let hub = self.hub.clone();
            std::thread::spawn(move || {
                while let Ok(ev) = rx.recv() {
                    if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev
                        && let Some(peer) = info.get_property_val_str("id")
                        && let Some(ip) = info.get_addresses_v4().into_iter().next()
                    {
                        hub.set_address(peer, &format!("{ip}:{}", info.get_port()));
                    }
                }
            });
        }
        Some(daemon)
    }

    /// A new pairing QR code: (SVG, its text). Valid two minutes, once.
    pub fn pair_qr(&mut self) -> (String, String) {
        self.ensure_listening();
        let port = self.port.unwrap_or(PORT);
        let mut ips = local_ips();
        if std::env::var_os("RB_SYNC_LOCAL").is_some() {
            // The Android emulator sees this PC's 127.0.0.1 as 10.0.2.2.
            ips = vec![std::net::Ipv4Addr::new(10, 0, 2, 2), std::net::Ipv4Addr::LOCALHOST];
        }
        let addresses = ips.into_iter().map(|ip| format!("{ip}:{port}")).collect();
        let text = self.hub.pair_offer(addresses);
        let svg = qrcode::QrCode::new(text.as_bytes()).map_or_else(
            |_| String::new(),
            |q| q.render::<qrcode::render::svg::Color<'_>>().min_dimensions(220, 220).quiet_zone(true).build(),
        );
        (svg, text)
    }
}

/// This PC's IPv4 addresses on local networks (and Tailscale/VPN ranges), for the QR code.
fn local_ips() -> Vec<std::net::Ipv4Addr> {
    let mut ips: Vec<std::net::Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(v4) if v4.is_private() || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])) => Some(v4),
            _ => None,
        })
        .collect();
    ips.sort_by_key(|ip| !ip.is_private());
    ips.dedup();
    ips
}

fn title_case(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut c = lower.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The device key: made once, kept in `sync-key.bin` encrypted with DPAPI (only this Windows user
/// on this PC can read it).
fn load_identity(data_dir: &Path) -> Identity {
    let path = data_dir.join(KEY_FILE);
    if let Ok(sealed) = std::fs::read(&path)
        && let Some(plain) = dpapi(&sealed, false)
        && plain.len() == 64
    {
        return Identity::from_parts(plain[..32].to_vec(), plain[32..].to_vec());
    }
    let id = Identity::generate();
    let mut plain = id.private.clone();
    plain.extend_from_slice(&id.public);
    if let Some(sealed) = dpapi(&plain, true) {
        let _ = ferrix_core::storage::write_atomic(&path, &sealed);
    }
    id
}

/// DPAPI for the current user: protect (`seal`) or unprotect `data`.
pub fn dpapi(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // Safety: valid input blob; the output is freed with LocalFree below.
    let ok = unsafe {
        if seal {
            CryptProtectData(&raw const input, windows::core::w!("Ferrix sync key"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut out)
        } else {
            CryptUnprotectData(&raw const input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut out)
        }
    };
    if ok.is_err() || out.pbData.is_null() {
        return None;
    }
    // Safety: DPAPI returned `cbData` bytes at `pbData`.
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dpapi_round_trip() {
        let sealed = super::dpapi(b"secret key bytes", true).unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(super::dpapi(&sealed, false).unwrap(), b"secret key bytes");
    }
}
