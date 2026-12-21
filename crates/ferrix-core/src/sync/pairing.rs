// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairing two devices: the PC shows a QR code (its key, addresses and a one-time secret that
//! expires after two minutes), the phone connects with that secret, both show the same six-digit
//! code and the user confirms on both. Then each remembers the other's key; unpaired devices get
//! nothing.

use super::wire::{Auth, Channel, Error, Identity, Incoming, VERSION, hex, unhex};
use crate::storage::{Storage, now_ms};
use serde::{Deserialize, Serialize};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub const DEVICES_FILE: &str = "devices.json";
/// How long a QR code can be used.
pub const OFFER_LIFETIME: Duration = Duration::from_secs(120);
/// Pairing attempts accepted per minute (a wrong guess costs the attacker the whole minute).
pub const ATTEMPTS_PER_MINUTE: usize = 5;
/// How long the other side's confirmation is waited for.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);

/// A paired device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Peer {
    /// Its public key in hex (its id).
    pub id: String,
    pub name: String,
    /// "windows" or "android".
    pub kind: String,
    /// Where it was last reached ("ip:port"), for the next connection without discovery.
    #[serde(default)]
    pub address: String,
    pub paired: i64,
    #[serde(default)]
    pub last_sync: i64,
}

/// What each side tells the other first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: u16,
}

impl Hello {
    pub fn new(identity: &Identity, name: &str, kind: &str) -> Hello {
        Hello { id: identity.id(), name: name.into(), kind: kind.into(), version: VERSION }
    }
}

/// The paired devices of this device, saved as `devices.json` (public keys only).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Devices {
    pub peers: Vec<Peer>,
}

impl Devices {
    pub fn load(storage: &Storage) -> Devices {
        storage.load(DEVICES_FILE)
    }

    pub fn save(&self, storage: &Storage) {
        if let Err(e) = storage.save(DEVICES_FILE, self) {
            eprintln!("[sync] could not save devices: {e}");
        }
    }

    pub fn is_paired(&self, key: &[u8]) -> bool {
        let id = hex(key);
        self.peers.iter().any(|p| p.id == id)
    }

    pub fn add(&mut self, peer: Peer) {
        self.peers.retain(|p| p.id != peer.id);
        self.peers.push(peer);
    }

    /// Forget a device: its key no longer gets in.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.peers.len();
        self.peers.retain(|p| p.id != id);
        before != self.peers.len()
    }
}

/// What the QR code holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Invite {
    pub key: Vec<u8>,
    /// "ip:port" addresses to try, in order.
    pub addresses: Vec<String>,
    pub secret: [u8; 32],
    pub name: String,
}

impl Invite {
    /// `ferrix-pair:1?k=<key>&s=<secret>&a=<addr>,<addr>&n=<name>` (hex; the name percent-encoded).
    pub fn to_uri(&self) -> String {
        let name: String = url::form_urlencoded::byte_serialize(self.name.as_bytes()).collect();
        format!(
            "ferrix-pair:{VERSION}?k={}&s={}&a={}&n={name}",
            hex(&self.key),
            hex(&self.secret),
            self.addresses.join(",")
        )
    }

    pub fn parse(uri: &str) -> Option<Invite> {
        let rest = uri.strip_prefix("ferrix-pair:")?;
        let (version, query) = rest.split_once('?')?;
        if version.parse::<u16>().ok()? != VERSION {
            return None;
        }
        let mut key = None;
        let mut secret = None;
        let mut addresses = Vec::new();
        let mut name = String::new();
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            match &*k {
                "k" => key = unhex(&v).filter(|k| k.len() == 32),
                "s" => secret = unhex(&v).and_then(|s| <[u8; 32]>::try_from(s).ok()),
                "a" => addresses = v.split(',').filter(|a| !a.is_empty()).map(str::to_string).collect(),
                "n" => name = v.into_owned(),
                _ => {}
            }
        }
        Some(Invite { key: key?, secret: secret?, addresses, name })
    }
}

/// The PC's side of a QR code: the secret, until it expires or is used once.
pub struct Offer {
    pub secret: [u8; 32],
    created: Instant,
    used: bool,
}

impl Offer {
    /// # Panics
    /// If the system has no random number source (it always has one).
    pub fn new() -> Offer {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).expect("system random numbers");
        Offer { secret, created: Instant::now(), used: false }
    }

    pub fn invite(&self, identity: &Identity, addresses: Vec<String>, name: &str) -> Invite {
        Invite { key: identity.public.clone(), addresses, secret: self.secret, name: name.into() }
    }

    /// The secret for one attempt, if still valid; the offer is spent either way.
    fn take(&mut self) -> Option<[u8; 32]> {
        if self.used || self.created.elapsed() > OFFER_LIFETIME {
            return None;
        }
        self.used = true;
        Some(self.secret)
    }

    pub fn expired(&self) -> bool {
        self.used || self.created.elapsed() > OFFER_LIFETIME
    }
}

impl Default for Offer {
    fn default() -> Self {
        Offer::new()
    }
}

/// Counts pairing attempts over the last minute.
#[derive(Default)]
pub struct RateLimit {
    attempts: Vec<Instant>,
}

impl RateLimit {
    /// Whether another attempt is allowed now (and counts it).
    pub fn allow(&mut self) -> bool {
        self.attempts.retain(|t| t.elapsed() < Duration::from_secs(60));
        if self.attempts.len() >= ATTEMPTS_PER_MINUTE {
            return false;
        }
        self.attempts.push(Instant::now());
        true
    }
}

/// A pairing waiting for the user: both sides show `code`; `finish` sends this side's answer
/// and waits for the other's.
pub struct Pending {
    channel: Channel,
    pub peer: Hello,
    pub code: String,
    address: String,
}

fn hello_exchange(channel: &mut Channel, me: &Hello) -> Result<Hello, Error> {
    channel.send(&serde_json::to_vec(me).map_err(|e| Error::Protocol(e.to_string()))?)?;
    let them: Hello = serde_json::from_slice(&channel.recv()?).map_err(|e| Error::Protocol(e.to_string()))?;
    if them.id != hex(&channel.remote) {
        return Err(Error::Pairing("the device's name tag does not match its key".into()));
    }
    Ok(them)
}

/// The phone's side: connect to the address from the QR code with its secret.
pub fn start(stream: TcpStream, identity: &Identity, invite: &Invite, me: &Hello) -> Result<Pending, Error> {
    let address = stream.peer_addr().map_or_else(|_| String::new(), |a| a.to_string());
    let mut channel = Channel::connect(stream, identity, &Auth::Pairing(&invite.secret), VERSION)?;
    if channel.remote != invite.key {
        return Err(Error::Pairing("not the device from the QR code".into()));
    }
    let peer = hello_exchange(&mut channel, me)?;
    let code = channel.confirmation_code();
    Ok(Pending { channel, peer, code, address })
}

/// The PC's side: answer a pairing connection with the offer's secret (once, rate limited).
pub fn answer(stream: TcpStream, identity: &Identity, offer: &mut Offer, limit: &mut RateLimit, me: &Hello) -> Result<Pending, Error> {
    answer_incoming(Incoming::read(stream)?, identity, offer, limit, me)
}

/// `answer` for a connection whose header was read already.
pub fn answer_incoming(incoming: Incoming, identity: &Identity, offer: &mut Offer, limit: &mut RateLimit, me: &Hello) -> Result<Pending, Error> {
    if !limit.allow() {
        return Err(Error::Pairing("too many attempts; wait a minute".into()));
    }
    let Some(secret) = offer.take() else {
        return Err(Error::Pairing("the code expired; show a new one".into()));
    };
    // The phone's address without its outgoing port (it listens on the usual one).
    let address = incoming.peer().rsplit_once(':').map_or_else(String::new, |(ip, _)| ip.trim_matches(['[', ']']).to_string());
    let mut channel = incoming.accept(identity, &Auth::Pairing(&secret))?;
    let peer = hello_exchange(&mut channel, me)?;
    let code = channel.confirmation_code();
    Ok(Pending { channel, peer, code, address })
}

impl Pending {
    /// This side's answer (the user confirmed the code or not), then the other's. Both yes: the
    /// paired device, to add to `Devices`.
    pub fn finish(mut self, accept: bool) -> Result<Peer, Error> {
        self.channel.set_timeout(CONFIRM_TIMEOUT);
        self.channel.send(if accept { b"yes" } else { b"no" })?;
        if !accept {
            return Err(Error::Pairing("not confirmed here".into()));
        }
        let theirs = self.channel.recv()?;
        if theirs != b"yes" {
            return Err(Error::Pairing("not confirmed on the other device".into()));
        }
        let Pending { channel, peer, address, .. } = self;
        channel.close();
        Ok(Peer { id: peer.id, name: peer.name, kind: peer.kind, address, paired: now_ms(), last_sync: 0 })
    }
}
