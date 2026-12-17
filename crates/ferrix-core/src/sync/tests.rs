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
    std::io::Write::write_all(&mut s, b"FERRIX-SYNC\x00\x01").unwrap();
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
