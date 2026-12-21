// SPDX-License-Identifier: GPL-3.0-or-later
//! Two endpoints in one process over localhost.

use super::pairing::{self, Devices, Hello, Invite, Offer, RateLimit};
use super::wire::{Auth, Channel, Error, Identity, MAX_MESSAGE, VERSION};
use std::net::{TcpListener, TcpStream};
use std::thread;

fn listener() -> (TcpListener, String) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = l.local_addr().unwrap().to_string();
    (l, a)
}

/// Pairs a phone with a PC; returns both identities and both device lists.
fn pair() -> (Identity, Devices, Identity, Devices) {
    let pc = Identity::generate();
    let phone = Identity::generate();
    let (l, addr) = listener();
    let mut offer = Offer::new();
    let invite = offer.invite(&pc, vec![addr.clone()], "PC");
    let uri = invite.to_uri();
    let pc2 = pc.clone();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let pending = pairing::answer(s, &pc2, &mut offer, &mut RateLimit::default(), &Hello::new(&pc2, "PC", "windows")).unwrap();
        (pending.code.clone(), pending.finish(true))
    });
    let invite = Invite::parse(&uri).expect("QR text parses");
    let pending = pairing::start(TcpStream::connect(&invite.addresses[0]).unwrap(), &phone, &invite, &Hello::new(&phone, "Phone", "android")).unwrap();
    assert_eq!(pending.peer.name, "PC");
    let code = pending.code.clone();
    let phone_side = pending.finish(true).unwrap();
    let (pc_code, pc_side) = server.join().unwrap();
    assert_eq!(code, pc_code, "both show the same code");
    assert_eq!(code.len(), 6);
    let pc_side = pc_side.unwrap();
    assert_eq!((pc_side.id.clone(), pc_side.kind.as_str()), (phone.id(), "android"));
    assert_eq!(phone_side.id, pc.id());
    let mut pc_devices = Devices::default();
    pc_devices.add(pc_side);
    let mut phone_devices = Devices::default();
    phone_devices.add(phone_side);
    (pc, pc_devices, phone, phone_devices)
}

#[test]
fn pairs_then_talks_encrypted() {
    let (pc, pc_devices, phone, phone_devices) = pair();
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| pc_devices.is_paired(k);
        let mut ch = Channel::accept(s, &pc, &Auth::Paired(&trusted)).unwrap();
        let got = ch.recv().unwrap();
        ch.send(&got).unwrap();
    });
    let trusted = |k: &[u8]| phone_devices.is_paired(k);
    let mut ch = Channel::connect(TcpStream::connect(addr).unwrap(), &phone, &Auth::Paired(&trusted), VERSION).unwrap();
    // A message longer than one Noise frame, to and back.
    let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    ch.send(&big).unwrap();
    assert_eq!(ch.recv().unwrap(), big);
    server.join().unwrap();
}

#[test]
fn an_unpaired_device_gets_nothing() {
    let (pc, pc_devices, _phone, _) = pair();
    let stranger = Identity::generate();
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| pc_devices.is_paired(k);
        Channel::accept(s, &pc, &Auth::Paired(&trusted)).err()
    });
    let anyone = |_: &[u8]| true;
    let client = Channel::connect(TcpStream::connect(addr).unwrap(), &stranger, &Auth::Paired(&anyone), VERSION);
    assert!(matches!(server.join().unwrap(), Some(Error::NotPaired)));
    // The stranger's channel is closed before anything is said.
    if let Ok(mut ch) = client {
        assert!(ch.recv().is_err());
    }
}

#[test]
fn a_removed_device_is_refused() {
    let (pc, mut pc_devices, phone, phone_devices) = pair();
    assert!(pc_devices.remove(&phone.id()));
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| pc_devices.is_paired(k);
        Channel::accept(s, &pc, &Auth::Paired(&trusted)).err()
    });
    let trusted = |k: &[u8]| phone_devices.is_paired(k);
    let _ = Channel::connect(TcpStream::connect(addr).unwrap(), &phone, &Auth::Paired(&trusted), VERSION);
    assert!(matches!(server.join().unwrap(), Some(Error::NotPaired)));
}

fn try_pairing(secret_ok: bool, expire: bool) -> (Result<pairing::Pending, Error>, Result<pairing::Pending, Error>) {
    let pc = Identity::generate();
    let phone = Identity::generate();
    let (l, addr) = listener();
    let mut offer = Offer::new();
    let mut invite = offer.invite(&pc, vec![addr.clone()], "PC");
    if !secret_ok {
        invite.secret[0] ^= 1;
    }
    if expire {
        let _ = Invite::parse(&invite.to_uri());
        // Spend the offer: an expired or used code behaves the same.
        let (a, b) = listener();
        let pc3 = pc.clone();
        let t = thread::spawn(move || {
            let (s, _) = a.accept().unwrap();
            let _ = pairing::answer(s, &pc3, &mut offer, &mut RateLimit::default(), &Hello::new(&pc3, "PC", "windows"));
            offer
        });
        let _ = pairing::start(TcpStream::connect(b).unwrap(), &phone, &invite, &Hello::new(&phone, "Phone", "android"));
        offer = t.join().unwrap();
    }
    let pc2 = pc.clone();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        pairing::answer(s, &pc2, &mut offer, &mut RateLimit::default(), &Hello::new(&pc2, "PC", "windows"))
    });
    let client = pairing::start(TcpStream::connect(addr).unwrap(), &phone, &invite, &Hello::new(&phone, "Phone", "android"));
    (server.join().unwrap(), client)
}

#[test]
fn a_wrong_pairing_secret_fails() {
    let (server, client) = try_pairing(false, false);
    assert!(server.is_err() && client.is_err());
}

#[test]
fn a_used_or_expired_code_fails() {
    let (server, client) = try_pairing(true, true);
    assert!(matches!(server, Err(Error::Pairing(_))));
    assert!(client.is_err());
}

#[test]
fn pairing_needs_a_yes_on_both_sides() {
    let pc = Identity::generate();
    let phone = Identity::generate();
    let (l, addr) = listener();
    let mut offer = Offer::new();
    let invite = offer.invite(&pc, vec![addr.clone()], "PC");
    let pc2 = pc.clone();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        pairing::answer(s, &pc2, &mut offer, &mut RateLimit::default(), &Hello::new(&pc2, "PC", "windows")).unwrap().finish(false)
    });
    let pending = pairing::start(TcpStream::connect(addr).unwrap(), &phone, &invite, &Hello::new(&phone, "Phone", "android")).unwrap();
    assert!(pending.finish(true).is_err());
    assert!(server.join().unwrap().is_err());
}

#[test]
fn other_protocol_versions_are_refused_with_a_reason() {
    let (pc, pc_devices, phone, phone_devices) = pair();
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| pc_devices.is_paired(k);
        Channel::accept(s, &pc, &Auth::Paired(&trusted)).err()
    });
    let trusted = |k: &[u8]| phone_devices.is_paired(k);
    let client = Channel::connect(TcpStream::connect(addr).unwrap(), &phone, &Auth::Paired(&trusted), VERSION + 1).err();
    assert!(matches!(client, Some(Error::Version { theirs: VERSION })));
    assert!(matches!(server.join().unwrap(), Some(Error::Version { theirs }) if theirs == VERSION + 1));
}

#[test]
fn pairing_attempts_are_rate_limited() {
    let mut limit = RateLimit::default();
    for _ in 0..pairing::ATTEMPTS_PER_MINUTE {
        assert!(limit.allow());
    }
    assert!(!limit.allow());
}

#[test]
fn oversized_messages_are_refused() {
    let (pc, pc_devices, phone, phone_devices) = pair();
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| pc_devices.is_paired(k);
        let mut ch = Channel::accept(s, &pc, &Auth::Paired(&trusted)).unwrap();
        ch.recv().err()
    });
    let trusted = |k: &[u8]| phone_devices.is_paired(k);
    let mut ch = Channel::connect(TcpStream::connect(addr).unwrap(), &phone, &Auth::Paired(&trusted), VERSION).unwrap();
    assert!(ch.send(&vec![0; MAX_MESSAGE + 1]).is_err(), "not sent");
    ch.send_header(u32::try_from(MAX_MESSAGE + 1).unwrap()).unwrap();
    assert!(matches!(server.join().unwrap(), Some(Error::Protocol(_))), "not accepted");
}

#[test]
fn a_dropped_connection_ends_with_an_error() {
    let pc = Identity::generate();
    let (l, addr) = listener();
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let anyone = |_: &[u8]| true;
        Channel::accept(s, &pc, &Auth::Paired(&anyone)).err()
    });
    // Says hello, then hangs up in the middle of the handshake.
    let mut s = TcpStream::connect(addr).unwrap();
    std::io::Write::write_all(&mut s, b"FERRIX-SYNC\x00\x01\x00").unwrap();
    drop(s);
    assert!(server.join().unwrap().is_some());
}

#[test]
fn the_qr_text_round_trips() {
    let pc = Identity::generate();
    let offer = Offer::new();
    let invite = offer.invite(&pc, vec!["192.168.1.5:47600".into(), "[fe80::1]:47600".into()], "Jörg's PC & co");
    assert_eq!(Invite::parse(&invite.to_uri()), Some(invite));
    assert_eq!(Invite::parse("ferrix-pair:99?k=00"), None);
}

// ---- Sync sessions ----

use super::engine::{self, Replicas, SentTab, SyncHello, Types};
use crate::bookmarks::Bookmarks;
use crate::history::History;

struct Device {
    id: Identity,
    trusted: Vec<Vec<u8>>,
    bookmarks: Bookmarks,
    history: History,
    replicas: Replicas,
    types: Types,
}

impl Device {
    fn new() -> Device {
        Device { id: Identity::generate(), trusted: vec![], bookmarks: Bookmarks::default(), history: History::default(), replicas: Replicas::default(), types: Types::default() }
    }
    /// What the app does after a local change: hand the documents to the engine.
    fn feed(&mut self) {
        let b = self.bookmarks.doc_mut().am.save();
        self.replicas.apply(engine::BOOKMARKS, &b);
        for (name, h) in self.history.sync_docs() {
            self.replicas.apply(&name, &h);
        }
    }
    fn hello(&self) -> SyncHello {
        SyncHello { id: self.id.id(), name: "d".into(), kind: "test".into(), docs: self.replicas.names(), types: self.types }
    }
    /// What the app does after a session: merge what it has not seen into its documents.
    fn take(&mut self) {
        for (name, bytes) in &self.replicas.pending() {
            match name.as_str() {
                engine::BOOKMARKS => { self.bookmarks.doc_mut().merge_bytes(bytes); self.bookmarks.rebuild(); }
                n if n.starts_with(engine::HISTORY) => { self.history.merge(n, bytes); }
                _ => {}
            }
        }
    }
}

/// One session between `a` (initiator) and `b`; returns both outcomes.
fn run(a: &mut Device, b: &mut Device, outbox: &[SentTab], cut: bool) -> (Result<engine::Outcome, Error>, Result<engine::Outcome, Error>) {
    a.trusted = vec![b.id.public.clone()];
    b.trusted = vec![a.id.public.clone()];
    let (l, addr) = listener();
    let b_id = b.id.clone();
    let b_trusted = b.trusted.clone();
    let b_hello = b.hello();
    let mut b_replicas = std::mem::take(&mut b.replicas);
    let server = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let trusted = |k: &[u8]| b_trusted.iter().any(|t| t == k);
        let mut ch = Channel::accept(s, &b_id, &Auth::Paired(&trusted)).unwrap();
        if cut {
            // Gives up almost at once: the session breaks off in the middle.
            ch.set_timeout(std::time::Duration::from_millis(1));
        }
        let out = engine::session(&mut ch, false, &b_hello, &mut b_replicas, &[]);
        (out, b_replicas)
    });
    let trusted = |k: &[u8]| a.trusted.iter().any(|t| t == k);
    let a_hello = a.hello();
    let out_a = Channel::connect(TcpStream::connect(addr).unwrap(), &a.id, &Auth::Paired(&trusted), VERSION)
        .and_then(|mut ch| engine::session(&mut ch, true, &a_hello, &mut a.replicas, outbox));
    let (out_b, replicas) = server.join().unwrap();
    b.replicas = replicas;
    (out_a, out_b)
}

fn titles(b: &Bookmarks) -> Vec<String> {
    b.items().iter().map(|x| x.title.clone()).collect()
}

#[test]
fn a_session_merges_both_sides() {
    let mut a = Device::new();
    let mut b = Device::new();
    a.bookmarks.add("A", "https://a.test/", None, 1);
    b.bookmarks.add("B", "https://b.test/", None, 2);
    a.history.record_visit("https://a.test/", "A", crate::storage::now_ms());
    a.feed();
    b.feed();
    let (oa, ob) = run(&mut a, &mut b, &[SentTab { url: "https://sent.test/".into(), title: "Sent".into() }], false);
    let (_, ob) = (oa.unwrap(), ob.unwrap());
    a.take();
    b.take();
    assert_eq!(titles(&a.bookmarks), titles(&b.bookmarks));
    assert_eq!(titles(&a.bookmarks).len(), 2);
    assert!(b.history.get("https://a.test/").is_some());
    assert_eq!(ob.tabs, vec![SentTab { url: "https://sent.test/".into(), title: "Sent".into() }]);
    // Nothing new: the next session changes nothing.
    let (oa, ob) = run(&mut a, &mut b, &[], false);
    oa.unwrap();
    ob.unwrap();
    assert!(a.replicas.pending().is_empty() && b.replicas.pending().is_empty());
}

#[test]
fn a_type_switched_off_is_not_exchanged() {
    let mut a = Device::new();
    let mut b = Device::new();
    b.types.history = false;
    a.history.record_visit("https://a.test/", "A", crate::storage::now_ms());
    a.bookmarks.add("A", "https://a.test/", None, 1);
    a.feed();
    b.feed();
    let (_, ob) = run(&mut a, &mut b, &[], false);
    ob.unwrap();
    b.take();
    assert!(b.history.entries().is_empty());
    assert_eq!(titles(&b.bookmarks), ["A"]);
}

#[test]
fn another_devices_tabs_are_passed_on() {
    let mut a = Device::new();
    let mut b = Device::new();
    let mut tabs = automerge::AutoCommit::new();
    automerge::transaction::Transactable::put(&mut tabs, automerge::ROOT, "name", "Laptop").unwrap();
    a.replicas.apply("tabs:laptop", &tabs.save());
    a.feed();
    b.feed();
    let (_, ob) = run(&mut a, &mut b, &[], false);
    ob.unwrap();
    assert!(b.replicas.docs.contains_key("tabs:laptop"));
}

#[test]
fn a_cut_session_then_a_full_one_converge() {
    let mut a = Device::new();
    let mut b = Device::new();
    for i in 0..300 {
        a.bookmarks.add(&format!("A{i}"), &format!("https://a{i}.test/"), None, i);
        b.bookmarks.add(&format!("B{i}"), &format!("https://b{i}.test/"), None, i);
    }
    a.feed();
    b.feed();
    let (oa, ob) = run(&mut a, &mut b, &[], true);
    assert!(oa.is_err() || ob.is_err(), "the cut session fails");
    let (oa, ob) = run(&mut a, &mut b, &[], false);
    oa.unwrap();
    ob.unwrap();
    a.take();
    b.take();
    assert_eq!(titles(&a.bookmarks), titles(&b.bookmarks));
    assert_eq!(a.bookmarks.items().len(), 600);
}

// ---- The hub: two devices end to end on localhost ----

use super::hub::{Events, Hub, RemoteTab, SyncedSettings};
use std::sync::mpsc;
use std::time::Duration as D;

#[derive(Debug)]
enum Ev {
    Changed(String, Vec<u8>),
    Settings,
    Tab(String, String),
    Pairing(String),
    Status,
}

struct Rec(Mutex<mpsc::Sender<Ev>>);
use std::sync::Mutex;

impl Events for Rec {
    fn changed(&self, doc: &str, bytes: &[u8]) {
        let _ = self.0.lock().unwrap().send(Ev::Changed(doc.into(), bytes.to_vec()));
    }
    fn settings(&self, s: &SyncedSettings) {
        let _ = s;
        let _ = self.0.lock().unwrap().send(Ev::Settings);
    }
    fn tab_received(&self, from: &str, tab: &SentTab) {
        let _ = self.0.lock().unwrap().send(Ev::Tab(from.into(), tab.url.clone()));
    }
    fn status(&self) {
        let _ = self.0.lock().unwrap().send(Ev::Status);
    }
    fn pairing(&self, code: &str, _peer: &str) {
        let _ = self.0.lock().unwrap().send(Ev::Pairing(code.into()));
    }
}

fn hub(name: &str, kind: &str) -> (Hub, mpsc::Receiver<Ev>) {
    let (tx, rx) = mpsc::channel();
    let h = Hub::new(crate::storage::Storage::memory(), Identity::generate(), name, kind, std::sync::Arc::new(Rec(Mutex::new(tx))));
    (h, rx)
}

/// The first event `pick` accepts, within 10 s.
fn wait<T>(rx: &mpsc::Receiver<Ev>, mut pick: impl FnMut(Ev) -> Option<T>) -> T {
    let end = std::time::Instant::now() + D::from_secs(10);
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now());
        let ev = rx.recv_timeout(left).expect("event in time");
        if let Some(t) = pick(ev) {
            return t;
        }
    }
}

#[test]
fn two_hubs_pair_and_sync() {
    let (pc, pc_rx) = hub("PC", "windows");
    let (phone, phone_rx) = hub("Phone", "android");
    let port = pc.listen(0).unwrap();
    let uri = pc.pair_offer(vec![format!("127.0.0.1:{port}")]);
    phone.pair_join(&uri).unwrap();
    let a = wait(&phone_rx, |e| if let Ev::Pairing(c) = e { Some(c) } else { None });
    let b = wait(&pc_rx, |e| if let Ev::Pairing(c) = e { Some(c) } else { None });
    assert_eq!(a, b);
    pc.confirm_pairing(true);
    phone.confirm_pairing(true);
    let end = std::time::Instant::now() + D::from_secs(10);
    while (pc.devices().is_empty() || phone.devices().is_empty()) && std::time::Instant::now() < end {
        std::thread::sleep(D::from_millis(50));
    }
    assert_eq!(pc.devices()[0].name, "Phone");
    assert_eq!(phone.devices()[0].kind, "windows");
    // The PC knows the phone's IP; in this test it listens elsewhere, so point it there.
    let phone_port = phone.listen(0).unwrap();
    pc.set_address(&phone.id(), &format!("127.0.0.1:{phone_port}"));

    // A bookmark from the phone reaches the PC's app; settings and tabs come along.
    let mut bm = crate::bookmarks::Bookmarks::default();
    bm.add("From phone", "https://phone.test/", None, 1);
    phone.local_change(engine::BOOKMARKS, bm.doc_mut().am.save());
    phone.set_settings(&SyncedSettings { engine: "google".into(), bead: true, bead_allowed: vec!["news.test".into()] });
    phone.set_tabs(&[RemoteTab { url: "https://open.test/".into(), title: "Open".into(), favicon: String::new(), last_used: 5 }]);
    phone.send_tab(&pc.id(), "https://sent.test/", "Sent");
    let bytes = wait(&pc_rx, |e| if let Ev::Changed(d, b) = e { (d == engine::BOOKMARKS).then_some(b) } else { None });
    let mut pc_bm = crate::bookmarks::Bookmarks::default();
    pc_bm.doc_mut().merge_bytes(&bytes);
    pc_bm.rebuild();
    assert_eq!(pc_bm.items()[0].title, "From phone");
    let (from, url) = wait(&pc_rx, |e| if let Ev::Tab(f, u) = e { Some((f, u)) } else { None });
    assert_eq!((from.as_str(), url.as_str()), ("Phone", "https://sent.test/"));
    let end = std::time::Instant::now() + D::from_secs(10);
    while pc.remote_tabs().is_empty() && std::time::Instant::now() < end {
        phone.sync_now();
        std::thread::sleep(D::from_millis(300));
    }
    assert_eq!(pc.remote_tabs()[0].tabs[0].url, "https://open.test/");
    assert_eq!(pc.remote_tabs()[0].name, "Phone");
    assert_eq!(pc.settings().unwrap().engine, "google");

    // Removed on the PC: the phone gets nothing any more.
    pc.remove_device(&phone.id());
    phone.sync_with(&pc.id());
    assert!(!phone.devices()[0].error.is_empty(), "the phone sees the refusal");
    pc.stop();
    phone.stop();
}

// ---- Nothing readable on the wire ----

/// A relay between two devices that records every byte both ways (a packet capture, in-process).
fn recording_relay(to: String) -> (String, std::sync::Arc<std::sync::Mutex<Vec<u8>>>) {
    use std::io::{Read, Write};
    let (l, addr) = listener();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let rec = seen.clone();
    thread::spawn(move || {
        for client in l.incoming() {
            let Ok(client) = client else { break };
            let Ok(server) = TcpStream::connect(&to) else { break };
            for (mut from, mut into) in [(client.try_clone().unwrap(), server.try_clone().unwrap()), (server, client)] {
                let rec = rec.clone();
                thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = from.read(&mut buf) {
                        if n == 0 || into.write_all(&buf[..n]).is_err() {
                            break;
                        }
                        rec.lock().unwrap().extend_from_slice(&buf[..n]);
                    }
                    let _ = into.shutdown(std::net::Shutdown::Write);
                });
            }
        }
    });
    (addr, seen)
}

#[test]
fn nothing_readable_goes_over_the_network() {
    let (pc, pc_rx) = hub("Jorg-PC-secretname", "windows");
    let (phone, phone_rx) = hub("Phone-secretname", "android");
    let port = pc.listen(0).unwrap();
    let (relay, seen) = recording_relay(format!("127.0.0.1:{port}"));
    // Pairing through the relay.
    let uri = pc.pair_offer(vec![relay.clone()]);
    phone.pair_join(&uri).unwrap();
    wait(&phone_rx, |e| if let Ev::Pairing(c) = e { Some(c) } else { None });
    wait(&pc_rx, |e| if let Ev::Pairing(c) = e { Some(c) } else { None });
    pc.confirm_pairing(true);
    phone.confirm_pairing(true);
    let end = std::time::Instant::now() + D::from_secs(10);
    while (pc.devices().is_empty() || phone.devices().is_empty()) && std::time::Instant::now() < end {
        std::thread::sleep(D::from_millis(50));
    }
    // A sync through the relay with a bookmark, history, open tabs, settings and a sent tab.
    phone.set_address(&pc.id(), &relay);
    let mut bm = crate::bookmarks::Bookmarks::default();
    bm.add("Secret bookmark title", "https://secret-bookmark.example/path", None, 1);
    let mut h = crate::history::History::default();
    h.record_visit("https://secret-history.example/", "Secret history title", crate::storage::now_ms());
    phone.local_change(engine::BOOKMARKS, bm.doc_mut().am.save());
    for (name, bytes) in h.sync_docs() {
        phone.local_change(&name, bytes);
    }
    phone.set_settings(&SyncedSettings { engine: "google".into(), bead: true, bead_allowed: vec!["secret-site.example".into()] });
    phone.set_tabs(&[RemoteTab { url: "https://secret-tab.example/".into(), title: "Secret tab title".into(), favicon: String::new(), last_used: 1 }]);
    phone.send_tab(&pc.id(), "https://secret-sent.example/", "Secret sent title");
    // The sent tab comes last in the session that also carried everything else.
    let mut history_seen = false;
    wait(&pc_rx, |e| match e {
        Ev::Changed(d, _) if d.starts_with(engine::HISTORY) => {
            history_seen = true;
            None
        }
        Ev::Tab(_, u) => Some(u),
        _ => None,
    });
    assert!(history_seen, "history went across");
    let bytes = seen.lock().unwrap().clone();
    assert!(bytes.len() > 1000, "traffic was recorded");
    for secret in ["secret", "Secret", "example", "https", "google", "Jorg", "Phone", "bookmark", "title"] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "\"{secret}\" readable on the wire");
    }
    // Only the protocol header is in the clear.
    assert!(bytes.windows(11).any(|w| w == b"FERRIX-SYNC"));
    pc.stop();
    phone.stop();
}
