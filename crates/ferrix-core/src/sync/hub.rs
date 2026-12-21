// SPDX-License-Identifier: GPL-3.0-or-later
//! A device's sync service, shared by the Windows and Android apps: it listens for paired
//! devices, pairs new ones, runs sessions on worker threads, keeps the synced settings and the
//! open-tabs documents, and tells the app what changed through `Events`. The app hands it every
//! change to its bookmarks and history (`local_change`) and merges what it gets back.
//!
//! Never fed anything from private windows or tabs: the apps only pass their normal profile.

use super::engine::{self, Replicas, SentTab, SyncHello, Types};
use super::pairing::{self, Devices, Hello, Invite, Offer, Peer, Pending, RateLimit};
use super::wire::{Auth, Channel, Error, Identity, Incoming, VERSION, hex};
use crate::storage::{Storage, now_ms};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The port Ferrix listens on (or the next free one).
pub const PORT: u16 = 47600;
/// Quiet time after a local change before syncing.
const DEBOUNCE_MS: i64 = 3000;
/// How long connecting to a device may take before it counts as not found.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const OUTBOX_FILE: &str = "sync-outbox.json";
/// Longest favicon (data URL) shared with open tabs; larger ones are left out.
const MAX_FAVICON: usize = 4096;

/// What the app is told (from worker threads).
pub trait Events: Send + Sync {
    /// Changes to the app's document `doc` (bookmarks, history): merge them in.
    fn changed(&self, doc: &str, bytes: &[u8]);
    /// The synced settings changed on another device.
    fn settings(&self, settings: &SyncedSettings);
    /// Another device sent a tab here.
    fn tab_received(&self, from: &str, tab: &SentTab);
    /// Devices, their status or their open tabs changed: refresh what is shown.
    fn status(&self);
    /// A pairing waits for the user: show `code` (and `peer`'s name), then `confirm_pairing`.
    fn pairing(&self, code: &str, peer: &str);
}

/// Settings that mean the same on every device.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncedSettings {
    pub engine: String,
    pub bead: bool,
    /// Sites where Bead is off.
    pub bead_allowed: Vec<String>,
}

/// An open tab as other devices see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub favicon: String,
    pub last_used: i64,
}

/// Another device's open tabs.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceTabs {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub updated: i64,
    pub tabs: Vec<RemoteTab>,
}

/// A paired device and how syncing with it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceStatus {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub address: String,
    pub last_sync: i64,
    /// Empty when the last attempt worked; otherwise why not, in plain words.
    pub error: String,
    pub syncing: bool,
}

impl DeviceStatus {
    /// What a device row says: "Syncing", the error, "Not synced yet" or "Synced 2 min ago".
    pub fn describe(&self, now: i64) -> String {
        if self.syncing {
            return "Syncing".into();
        }
        if !self.error.is_empty() {
            return self.error.clone();
        }
        if self.last_sync == 0 {
            return "Not synced yet".into();
        }
        let min = (now - self.last_sync).max(0) / 60_000;
        match min {
            0 => "Synced just now".into(),
            1..=59 => format!("Synced {min} min ago"),
            60..=1439 => format!("Synced {} h ago", min / 60),
            _ => format!("Synced {} days ago", min / 1440),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Outbox {
    items: Vec<(String, SentTab)>,
}

/// What `Devices` keeps besides the peers: the types this device syncs.
#[derive(Default, Serialize, Deserialize)]
struct Prefs {
    #[serde(default)]
    types: Option<Types>,
}

struct Shared {
    storage: Storage,
    identity: Identity,
    name: String,
    kind: String,
    events: Arc<dyn Events>,
    devices: Mutex<Devices>,
    types: Mutex<Types>,
    /// Held while a session runs (worker threads); the app's calls only queue.
    replicas: Mutex<Replicas>,
    queue: Mutex<Vec<(String, Vec<u8>)>>,
    offer: Mutex<Option<Offer>>,
    limit: Mutex<RateLimit>,
    pending: Mutex<Option<Pending>>,
    outbox: Mutex<Outbox>,
    status: Mutex<HashMap<String, (String, bool)>>,
    /// When to sync after local changes (ms; 0 = nothing waiting).
    due: AtomicI64,
    stopped: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn file_of(doc: &str) -> String {
    format!("sync-{}.automerge", doc.replace(':', "-"))
}

/// The sync service. Cheap to clone (shared state).
#[derive(Clone)]
pub struct Hub {
    s: Arc<Shared>,
}

impl Hub {
    /// Starts the service for this device (`kind`: "windows" or "android"). `identity` comes from
    /// the app's secure storage (DPAPI, Android Keystore).
    pub fn new(storage: Storage, identity: Identity, name: &str, kind: &str, events: Arc<dyn Events>) -> Hub {
        let devices = Devices::load(&storage);
        let prefs: Prefs = storage.load("sync-prefs.json");
        let outbox: Outbox = storage.load(OUTBOX_FILE);
        let mut replicas = Replicas::default();
        let mut own = vec![engine::SETTINGS.to_string(), format!("{}{}", engine::TABS, identity.id())];
        own.extend(devices.peers.iter().map(|p| format!("{}{}", engine::TABS, p.id)));
        for doc in own {
            if let Some(bytes) = storage.load_bytes(&file_of(&doc)) {
                replicas.apply(&doc, &bytes);
            }
        }
        let hub = Hub {
            s: Arc::new(Shared {
                storage,
                identity,
                name: name.into(),
                kind: kind.into(),
                events,
                devices: Mutex::new(devices),
                types: Mutex::new(prefs.types.unwrap_or_default()),
                replicas: Mutex::new(replicas),
                queue: Mutex::new(Vec::new()),
                offer: Mutex::new(None),
                limit: Mutex::new(RateLimit::default()),
                pending: Mutex::new(None),
                outbox: Mutex::new(outbox),
                status: Mutex::new(HashMap::new()),
                due: AtomicI64::new(0),
                stopped: AtomicBool::new(false),
            }),
        };
        let h = hub.clone();
        let _ = std::thread::Builder::new().name("ferrix-sync-timer".into()).spawn(move || h.timer());
        hub
    }

    pub fn id(&self) -> String {
        self.s.identity.id()
    }

    /// Stops listening and syncing (on exit).
    pub fn stop(&self) {
        self.s.stopped.store(true, Ordering::SeqCst);
    }

    // ---- What the app feeds in ----

    /// A change to the app's document (`engine::BOOKMARKS`, a history period): its saved bytes or
    /// the changes since the last save. Syncs a few seconds later.
    pub fn local_change(&self, doc: &str, bytes: Vec<u8>) {
        // The sync names, not the file names (a mix-up would quietly sync nothing).
        debug_assert!(doc == engine::BOOKMARKS || doc.starts_with(engine::HISTORY), "unknown document {doc}");
        if !bytes.is_empty() {
            lock(&self.s.queue).push((doc.to_string(), bytes));
            self.sync_soon();
        }
    }

    /// This device's settings (when they change, and once at start).
    pub fn set_settings(&self, settings: &SyncedSettings) {
        let mut r = lock(&self.s.replicas);
        let doc = r.docs.entry(engine::SETTINGS.into()).or_default();
        if read_settings(doc).as_ref() == Some(settings) {
            return;
        }
        write_settings(doc, settings);
        let bytes = doc.save();
        // The app has these values already.
        r.apply(engine::SETTINGS, &bytes);
        drop(r);
        self.save_doc(engine::SETTINGS);
        self.sync_soon();
    }

    /// This device's open tabs (never private ones).
    pub fn set_tabs(&self, tabs: &[RemoteTab]) {
        let name = format!("{}{}", engine::TABS, self.id());
        let mut r = lock(&self.s.replicas);
        let doc = r.docs.entry(name.clone()).or_default();
        if read_tabs(doc).1 == tabs {
            return;
        }
        let _ = doc.put(automerge::ROOT, "name", self.s.name.as_str());
        let _ = doc.put(automerge::ROOT, "kind", self.s.kind.as_str());
        let _ = doc.put(automerge::ROOT, "updated", now_ms());
        // Only this device writes this document: replace the list.
        if let Ok(list) = doc.put_object(automerge::ROOT, "tabs", ObjType::List) {
            for (i, t) in tabs.iter().enumerate() {
                if let Ok(m) = doc.insert_object(&list, i, ObjType::Map) {
                    let _ = doc.put(&m, "url", t.url.as_str());
                    let _ = doc.put(&m, "title", t.title.as_str());
                    if t.favicon.len() <= MAX_FAVICON {
                        let _ = doc.put(&m, "favicon", t.favicon.as_str());
                    }
                    let _ = doc.put(&m, "last_used", t.last_used);
                }
            }
        }
        drop(r);
        self.save_doc(&name);
        self.sync_soon();
    }

    /// Which kinds of data this device syncs.
    pub fn types(&self) -> Types {
        *lock(&self.s.types)
    }

    pub fn set_types(&self, types: Types) {
        *lock(&self.s.types) = types;
        let _ = self.s.storage.save("sync-prefs.json", &Prefs { types: Some(types) });
        self.sync_soon();
    }

    // ---- What the app shows ----

    pub fn devices(&self) -> Vec<DeviceStatus> {
        let status = lock(&self.s.status).clone();
        lock(&self.s.devices)
            .peers
            .iter()
            .map(|p| {
                let (error, syncing) = status.get(&p.id).cloned().unwrap_or_default();
                DeviceStatus {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                    address: p.address.clone(),
                    last_sync: p.last_sync,
                    error,
                    syncing,
                }
            })
            .collect()
    }

    /// Open tabs of the paired devices (newest device first).
    pub fn remote_tabs(&self) -> Vec<DeviceTabs> {
        let peers: Vec<Peer> = lock(&self.s.devices).peers.clone();
        let r = lock(&self.s.replicas);
        let mut out: Vec<DeviceTabs> = peers
            .iter()
            .filter_map(|p| {
                let doc = r.docs.get(&format!("{}{}", engine::TABS, p.id))?;
                let (meta, tabs) = read_tabs(doc);
                Some(DeviceTabs { id: p.id.clone(), name: meta.0.unwrap_or_else(|| p.name.clone()), kind: p.kind.clone(), updated: meta.1, tabs })
            })
            .collect();
        out.sort_by_key(|d| std::cmp::Reverse(d.updated));
        out
    }

    /// The synced settings as they are now (after a session they may come from another device).
    pub fn settings(&self) -> Option<SyncedSettings> {
        lock(&self.s.replicas).docs.get(engine::SETTINGS).and_then(read_settings)
    }

    // ---- Pairing ----

    /// The PC's side: a new QR text (valid two minutes, once), with this device's addresses.
    pub fn pair_offer(&self, addresses: Vec<String>) -> String {
        let offer = Offer::new();
        let uri = offer.invite(&self.s.identity, addresses, &self.s.name).to_uri();
        *lock(&self.s.offer) = Some(offer);
        uri
    }

    /// The phone's side: pair with the device in the QR text (in the background; `Events::pairing`
    /// then asks the user to compare the codes).
    pub fn pair_join(&self, uri: &str) -> Result<(), Error> {
        let invite = Invite::parse(uri).ok_or_else(|| Error::Pairing("not a Ferrix pairing code".into()))?;
        let h = self.clone();
        std::thread::spawn(move || {
            let result = connect_any(&invite.addresses).and_then(|stream| {
                let me = Hello::new(&h.s.identity, &h.s.name, &h.s.kind);
                pairing::start(stream, &h.s.identity, &invite, &me)
            });
            h.pending_or_error(result);
        });
        Ok(())
    }

    fn pending_or_error(&self, result: Result<Pending, Error>) {
        match result {
            Ok(p) => {
                let (code, name) = (p.code.clone(), p.peer.name.clone());
                *lock(&self.s.pending) = Some(p);
                self.s.events.pairing(&code, &name);
            }
            Err(e) => {
                lock(&self.s.status).insert(String::new(), (e.to_string(), false));
                self.s.events.status();
            }
        }
    }

    /// The user's answer to the shown code. On both sides yes, the device is paired and syncs.
    pub fn confirm_pairing(&self, accept: bool) {
        let Some(pending) = lock(&self.s.pending).take() else { return };
        let h = self.clone();
        std::thread::spawn(move || {
            match pending.finish(accept) {
                Ok(peer) => {
                    let id = peer.id.clone();
                    let mut d = lock(&h.s.devices);
                    d.add(peer);
                    d.save(&h.s.storage);
                    drop(d);
                    lock(&h.s.status).remove("");
                    h.s.events.status();
                    h.sync_with(&id);
                }
                Err(e) => {
                    lock(&h.s.status).insert(String::new(), (e.to_string(), false));
                    h.s.events.status();
                }
            }
        });
    }

    /// The last pairing problem, if any (shown under "Pair a phone").
    pub fn pairing_error(&self) -> String {
        lock(&self.s.status).get("").map_or_else(String::new, |e| e.0.clone())
    }

    /// Forget a device: its key no longer gets in, its tabs are gone from here.
    pub fn remove_device(&self, id: &str) {
        let mut d = lock(&self.s.devices);
        if d.remove(id) {
            d.save(&self.s.storage);
        }
        drop(d);
        lock(&self.s.replicas).docs.remove(&format!("{}{id}", engine::TABS));
        lock(&self.s.outbox).items.retain(|(to, _)| to != id);
        self.s.events.status();
    }

    /// A device's address, from discovery or typed in Settings ("ip:port").
    pub fn set_address(&self, id: &str, address: &str) {
        let mut d = lock(&self.s.devices);
        if let Some(p) = d.peers.iter_mut().find(|p| p.id == id)
            && p.address != address
        {
            p.address = address.into();
            d.save(&self.s.storage);
        }
    }

    // ---- Send tab ----

    /// Sends a tab to device `id`: now if it can be reached, else when it next syncs.
    pub fn send_tab(&self, id: &str, url: &str, title: &str) {
        let mut o = lock(&self.s.outbox);
        o.items.push((id.into(), SentTab { url: url.into(), title: title.into() }));
        let _ = self.s.storage.save(OUTBOX_FILE, &*o);
        drop(o);
        let h = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || h.sync_with(&id));
    }

    // ---- Network ----

    /// Listens on `port` (or the next free one up to 10 further) on all interfaces; returns the
    /// port. Each connection is handled on its own thread.
    pub fn listen(&self, port: u16) -> std::io::Result<u16> {
        self.listen_on(std::net::Ipv4Addr::UNSPECIFIED, port)
    }

    /// `listen` on one address (tests: 127.0.0.1, which no firewall asks about).
    pub fn listen_on(&self, ip: std::net::Ipv4Addr, port: u16) -> std::io::Result<u16> {
        let listener = (port..port.saturating_add(10))
            .find_map(|p| TcpListener::bind((ip, p)).ok())
            .ok_or_else(|| std::io::Error::other("no free port"))?;
        let bound = listener.local_addr()?.port();
        let h = self.clone();
        std::thread::Builder::new().name("ferrix-sync-listen".into()).spawn(move || {
            for stream in listener.incoming() {
                if h.s.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let h = h.clone();
                std::thread::spawn(move || {
                    if let Err(e) = h.answer(stream) {
                        eprintln!("[sync] incoming: {e}");
                    }
                });
            }
        })?;
        Ok(bound)
    }

    fn answer(&self, stream: TcpStream) -> Result<(), Error> {
        let incoming = Incoming::read(stream)?;
        if incoming.pairing {
            let me = Hello::new(&self.s.identity, &self.s.name, &self.s.kind);
            let result = {
                let mut offer = lock(&self.s.offer);
                match offer.as_mut() {
                    Some(o) => pairing::answer_incoming(incoming, &self.s.identity, o, &mut lock(&self.s.limit), &me),
                    None => Err(Error::Pairing("no pairing code is shown".into())),
                }
            };
            self.pending_or_error(result);
            return Ok(());
        }
        let devices = lock(&self.s.devices).clone();
        let trusted = |k: &[u8]| devices.is_paired(k);
        let mut ch = incoming.accept(&self.s.identity, &Auth::Paired(&trusted))?;
        let id = hex(&ch.remote);
        self.run(&mut ch, false, &id);
        Ok(())
    }

    /// Sync with every paired device that has an address (in the background).
    pub fn sync_now(&self) {
        let ids: Vec<String> = lock(&self.s.devices).peers.iter().filter(|p| !p.address.is_empty()).map(|p| p.id.clone()).collect();
        for id in ids {
            let h = self.clone();
            std::thread::spawn(move || h.sync_with(&id));
        }
    }

    /// Sync a few seconds from now (after the last of a burst of changes).
    pub fn sync_soon(&self) {
        self.s.due.store(now_ms() + DEBOUNCE_MS, Ordering::SeqCst);
    }

    fn timer(&self) {
        while !self.s.stopped.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
            let due = self.s.due.load(Ordering::SeqCst);
            if due != 0 && now_ms() >= due {
                self.s.due.store(0, Ordering::SeqCst);
                self.flush_queue();
                self.sync_now();
            }
        }
    }

    /// Connects to device `id` and runs a session (on the calling thread).
    pub fn sync_with(&self, id: &str) {
        let Some(peer) = lock(&self.s.devices).peers.iter().find(|p| p.id == id).cloned() else { return };
        let result = connect_any(std::slice::from_ref(&with_port(&peer.address))).and_then(|stream| {
            let devices = lock(&self.s.devices).clone();
            let trusted = |k: &[u8]| devices.is_paired(k);
            Channel::connect(stream, &self.s.identity, &Auth::Paired(&trusted), VERSION)
        });
        match result {
            Ok(mut ch) => self.run(&mut ch, true, id),
            Err(e) => self.set_status(id, &friendly(&e, &peer)),
        }
    }

    /// One session with `id` on an open channel; afterwards hands the app what changed.
    fn run(&self, ch: &mut Channel, initiator: bool, id: &str) {
        self.set_syncing(id, true);
        self.flush_queue();
        let outbox: Vec<SentTab> = lock(&self.s.outbox).items.iter().filter(|(to, _)| to == id).map(|(_, t)| t.clone()).collect();
        let me = {
            let mut r = lock(&self.s.replicas);
            // History periods too old to keep are dropped here as in the app.
            let now = now_ms();
            r.docs.retain(|n, _| !crate::history::expired(n, now));
            SyncHello { id: self.id(), name: self.s.name.clone(), kind: self.s.kind.clone(), docs: r.names(), types: self.types() }
        };
        let settings_before = self.settings();
        let result = {
            let mut r = lock(&self.s.replicas);
            engine::session(ch, initiator, &me, &mut r, &outbox)
        };
        // Whatever arrived (also from a session cut short) goes to the app.
        let pending = lock(&self.s.replicas).pending();
        for (doc, bytes) in &pending {
            match doc.as_str() {
                d if d == engine::BOOKMARKS || d.starts_with(engine::HISTORY) => self.s.events.changed(doc, bytes),
                _ => self.save_doc(doc),
            }
        }
        if let Some(now) = self.settings()
            && settings_before.as_ref() != Some(&now)
            && pending.iter().any(|(d, _)| d == engine::SETTINGS)
        {
            self.s.events.settings(&now);
        }
        match result {
            Ok(out) => {
                if !outbox.is_empty() {
                    let mut o = lock(&self.s.outbox);
                    o.items.retain(|(to, t)| !(to == id && outbox.contains(t)));
                    let _ = self.s.storage.save(OUTBOX_FILE, &*o);
                }
                let from = out.peer.as_ref().map_or_else(String::new, |p| p.name.clone());
                for t in &out.tabs {
                    self.s.events.tab_received(&from, t);
                }
                let mut d = lock(&self.s.devices);
                if let Some(p) = d.peers.iter_mut().find(|p| p.id == id) {
                    p.last_sync = now_ms();
                    if let Some(hello) = &out.peer {
                        p.name.clone_from(&hello.name);
                    }
                }
                d.save(&self.s.storage);
                drop(d);
                self.set_status(id, "");
            }
            Err(e) => self.set_status(id, &format!("Sync stopped: {e}")),
        }
    }

    fn flush_queue(&self) {
        let queued: Vec<(String, Vec<u8>)> = std::mem::take(&mut *lock(&self.s.queue));
        if queued.is_empty() {
            return;
        }
        let mut r = lock(&self.s.replicas);
        for (doc, bytes) in queued {
            r.apply(&doc, &bytes);
        }
    }

    fn save_doc(&self, doc: &str) {
        let bytes = lock(&self.s.replicas).docs.get_mut(doc).map(AutoCommit::save);
        if let Some(bytes) = bytes {
            let _ = self.s.storage.save_bytes(&file_of(doc), bytes);
        }
    }

    fn set_syncing(&self, id: &str, on: bool) {
        lock(&self.s.status).entry(id.into()).or_default().1 = on;
        self.s.events.status();
    }

    fn set_status(&self, id: &str, error: &str) {
        lock(&self.s.status).insert(id.into(), (error.into(), false));
        self.s.events.status();
    }
}

/// An address as typed or stored ("ip", "ip:port", "host:port", "[v6]:port") with the usual port
/// added when it has none.
fn with_port(address: &str) -> String {
    if let Ok(ip) = address.parse::<std::net::IpAddr>() {
        return std::net::SocketAddr::new(ip, PORT).to_string();
    }
    if address.parse::<std::net::SocketAddr>().is_ok() || address.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok()) {
        return address.into();
    }
    format!("{address}:{PORT}")
}

/// The first of `addresses` that answers.
fn connect_any(addresses: &[String]) -> Result<TcpStream, Error> {
    let mut last = Error::Io(std::io::Error::other("no address"));
    for a in addresses {
        let Ok(mut addrs) = a.to_socket_addrs() else { continue };
        if let Some(addr) = addrs.next() {
            match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
                Ok(s) => return Ok(s),
                Err(e) => last = Error::Io(e),
            }
        }
    }
    Err(last)
}

/// What the user reads when a device cannot be reached.
fn friendly(e: &Error, peer: &Peer) -> String {
    let what = if peer.kind == "windows" { "PC" } else { "Phone" };
    match e {
        Error::Io(_) => format!("{what} not found on this network"),
        Error::NotPaired => format!("{what} no longer knows this device; pair again"),
        Error::Version { .. } => "Update Ferrix on both devices".into(),
        other => other.to_string(),
    }
}

fn read_settings(doc: &AutoCommit) -> Option<SyncedSettings> {
    let engine = match doc.get(automerge::ROOT, "engine").ok()?? {
        (Value::Scalar(s), _) => s.as_str().map(str::to_string)?,
        _ => return None,
    };
    let bead = matches!(doc.get(automerge::ROOT, "bead"), Ok(Some((Value::Scalar(s), _))) if matches!(s.as_ref(), ScalarValue::Boolean(true)));
    let mut bead_allowed = match doc.get(automerge::ROOT, "allowed") {
        Ok(Some((Value::Object(ObjType::Map), m))) => doc.keys(&m).collect(),
        _ => Vec::new(),
    };
    bead_allowed.sort();
    Some(SyncedSettings { engine, bead, bead_allowed })
}

fn write_settings(doc: &mut AutoCommit, s: &SyncedSettings) {
    let _ = doc.put(automerge::ROOT, "engine", s.engine.as_str());
    let _ = doc.put(automerge::ROOT, "bead", s.bead);
    let map = match doc.get(automerge::ROOT, "allowed") {
        Ok(Some((Value::Object(ObjType::Map), m))) => m,
        _ => match doc.put_object(automerge::ROOT, "allowed", ObjType::Map) {
            Ok(m) => m,
            Err(_) => return,
        },
    };
    let have: Vec<String> = doc.keys(&map).collect();
    for site in &have {
        if !s.bead_allowed.contains(site) {
            let _ = doc.delete(&map, site.as_str());
        }
    }
    for site in &s.bead_allowed {
        if !have.contains(site) {
            let _ = doc.put(&map, site.as_str(), true);
        }
    }
}

/// ((name, updated), tabs) of an open-tabs document.
fn read_tabs(doc: &AutoCommit) -> ((Option<String>, i64), Vec<RemoteTab>) {
    let s = |obj: &automerge::ObjId, k: &str| match doc.get(obj, k) {
        Ok(Some((Value::Scalar(v), _))) => v.as_str().map(str::to_string),
        _ => None,
    };
    let n = |obj: &automerge::ObjId, k: &str| match doc.get(obj, k) {
        Ok(Some((Value::Scalar(v), _))) => v.as_i64(),
        _ => None,
    };
    let root = automerge::ROOT;
    let meta = (s(&root, "name"), n(&root, "updated").unwrap_or(0));
    let mut tabs = Vec::new();
    if let Ok(Some((Value::Object(ObjType::List), list))) = doc.get(&root, "tabs") {
        for i in 0..doc.length(&list) {
            if let Ok(Some((Value::Object(ObjType::Map), m))) = doc.get(&list, i) {
                tabs.push(RemoteTab {
                    url: s(&m, "url").unwrap_or_default(),
                    title: s(&m, "title").unwrap_or_default(),
                    favicon: s(&m, "favicon").unwrap_or_default(),
                    last_used: n(&m, "last_used").unwrap_or(0),
                });
            }
        }
    }
    (meta, tabs)
}
