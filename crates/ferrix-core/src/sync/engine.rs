// SPDX-License-Identifier: GPL-3.0-or-later
//! One sync session over an encrypted channel: both sides say what they have, then exchange
//! automerge sync messages for every shared document in alternating rounds (the initiator first;
//! one side writes while the other reads, so large first syncs cannot deadlock on full buffers),
//! until a round in both directions carries nothing. Sent tabs travel in the first round.
//!
//! Messages (inside the channel): 1 hello (JSON), 2 sync (u16 name length, name, automerge sync
//! message), 3 end of round (u32 messages in it), 4 sent tab (JSON).

use super::wire::{Channel, Error};
use automerge::AutoCommit;
use automerge::sync::{Message, State, SyncDoc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub const BOOKMARKS: &str = "bookmarks";
/// History, one document per period: `history:<period>` (see `crate::history`).
pub const HISTORY: &str = "history:";
pub const SETTINGS: &str = "settings";
/// Each device's open tabs: `tabs:<device id>`, written only by that device.
pub const TABS: &str = "tabs:";
/// Rounds after which a session gives up (a peer that never goes quiet).
const MAX_ROUNDS: usize = 500;

/// Which kinds of data this device syncs (Settings > Devices).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Types {
    pub bookmarks: bool,
    pub history: bool,
    pub settings: bool,
    pub tabs: bool,
}

impl Default for Types {
    fn default() -> Self {
        Types { bookmarks: true, history: true, settings: true, tabs: true }
    }
}

impl Types {
    /// Whether the document `name` is a kind both sides sync.
    pub fn allow(&self, other: &Types, name: &str) -> bool {
        let pick = |t: &Types| match name {
            BOOKMARKS => t.bookmarks,
            SETTINGS => t.settings,
            n if n.starts_with(HISTORY) => t.history,
            n => n.starts_with(TABS) && t.tabs,
        };
        pick(self) && pick(other)
    }
}

/// What each side says first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncHello {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub docs: Vec<String>,
    pub types: Types,
}

/// A tab sent to another device ("Send to device").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentTab {
    pub url: String,
    pub title: String,
}

/// The engine's copies of the synced documents, by name, and how far the app has them.
#[derive(Default)]
pub struct Replicas {
    pub docs: BTreeMap<String, AutoCommit>,
    /// The heads the app has seen of each document (its own changes, and changes `pending` gave).
    delivered: HashMap<String, Vec<automerge::ChangeHash>>,
}

impl Replicas {
    /// Takes in changes made by the app (a saved document or the changes since the last save).
    pub fn apply(&mut self, name: &str, bytes: &[u8]) {
        let doc = self.docs.entry(name.to_string()).or_default();
        let before = doc.get_heads();
        if let Err(e) = doc.load_incremental(bytes) {
            eprintln!("[sync] change to {name} not taken: {e}");
            return;
        }
        // The app's own changes need not come back to it, unless it still lacks some.
        let seen = self.delivered.entry(name.to_string()).or_default();
        if *seen == before {
            *seen = doc.get_heads();
        }
    }

    /// Changes the app has not seen yet, per document (from sessions, also ones cut short).
    pub fn pending(&mut self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for (name, doc) in &mut self.docs {
            let heads = doc.get_heads();
            let seen = self.delivered.entry(name.clone()).or_default();
            if *seen != heads {
                out.push((name.clone(), doc.save_after(seen)));
                *seen = heads;
            }
        }
        out
    }

    pub fn names(&self) -> Vec<String> {
        self.docs.keys().cloned().collect()
    }
}

/// What a session brought: the peer and the tabs sent to this device. The documents' changes
/// are in the replicas: `Replicas::pending` hands them to the app (after a session cut short too).
#[derive(Debug, Default)]
pub struct Outcome {
    pub peer: Option<SyncHello>,
    pub tabs: Vec<SentTab>,
}

fn encode(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(body.len() + 1);
    m.push(kind);
    m.extend_from_slice(body);
    m
}

fn json<T: Serialize>(kind: u8, v: &T) -> Result<Vec<u8>, Error> {
    Ok(encode(kind, &serde_json::to_vec(v).map_err(|e| Error::Protocol(e.to_string()))?))
}

fn parse<T: for<'a> Deserialize<'a>>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|e| Error::Protocol(e.to_string()))
}

/// Runs one session. `outbox`: tabs to hand the peer. The peer's id is checked against the key
/// it proved in the handshake.
pub fn session(ch: &mut Channel, initiator: bool, me: &SyncHello, replicas: &mut Replicas, outbox: &[SentTab]) -> Result<Outcome, Error> {
    // Hellos, one direction at a time.
    let hello = json(1, me)?;
    let read_hello = |ch: &mut Channel| -> Result<SyncHello, Error> {
        let m = ch.recv()?;
        match m.split_first() {
            Some((1, body)) => parse(body),
            _ => Err(Error::Protocol("expected hello".into())),
        }
    };
    let peer = if initiator {
        ch.send(&hello)?;
        read_hello(ch)?
    } else {
        let p = read_hello(ch)?;
        ch.send(&hello)?;
        p
    };
    if peer.id != super::wire::hex(&ch.remote) {
        return Err(Error::Protocol("hello does not match the device's key".into()));
    }

    // The documents both sides sync; a peer's document this side lacks starts empty here.
    let mut names: Vec<String> = me.docs.iter().chain(&peer.docs).cloned().collect();
    names.sort();
    names.dedup();
    // Not history periods too old to keep (the peer's clock may say otherwise for a moment).
    let now = crate::storage::now_ms();
    names.retain(|n| me.types.allow(&peer.types, n) && !crate::history::expired(n, now));
    for n in &names {
        replicas.docs.entry(n.clone()).or_default();
    }
    let mut states: HashMap<String, State> = names.iter().map(|n| (n.clone(), State::new())).collect();
    let mut tabs = Vec::new();

    let mut first = true;
    for _ in 0..MAX_ROUNDS {
        let out = if first { outbox } else { &[] };
        let (sent, got) = if initiator {
            let s = send_round(ch, out, &names, replicas, &mut states)?;
            (s, recv_round(ch, replicas, &mut states, &mut tabs)?)
        } else {
            let g = recv_round(ch, replicas, &mut states, &mut tabs)?;
            (send_round(ch, out, &names, replicas, &mut states)?, g)
        };
        first = false;
        if sent == 0 && got == 0 {
            return Ok(Outcome { peer: Some(peer), tabs });
        }
    }
    Err(Error::Protocol("the session did not settle".into()))
}

/// This side's messages for one round, then its end marker; returns how many.
fn send_round(ch: &mut Channel, outbox: &[SentTab], names: &[String], replicas: &mut Replicas, states: &mut HashMap<String, State>) -> Result<u32, Error> {
    let mut n = 0u32;
    for t in outbox {
        ch.send(&json(4, t)?)?;
        n += 1;
    }
    for name in names {
        let (Some(doc), Some(state)) = (replicas.docs.get_mut(name), states.get_mut(name)) else { continue };
        if let Some(msg) = doc.sync().generate_sync_message(state) {
            let len = u16::try_from(name.len()).map_err(|_| Error::Protocol("name".into()))?;
            let mut body = len.to_be_bytes().to_vec();
            body.extend_from_slice(name.as_bytes());
            body.extend_from_slice(&msg.encode());
            ch.send(&encode(2, &body))?;
            n += 1;
        }
    }
    ch.send(&encode(3, &n.to_be_bytes()))?;
    Ok(n)
}

/// The other side's messages for one round; returns how many (checked against its end marker).
fn recv_round(ch: &mut Channel, replicas: &mut Replicas, states: &mut HashMap<String, State>, tabs: &mut Vec<SentTab>) -> Result<u32, Error> {
    let mut n = 0u32;
    loop {
        let m = ch.recv()?;
        match m.split_first() {
            Some((2, body)) if body.len() >= 2 => {
                let len = usize::from(u16::from_be_bytes([body[0], body[1]]));
                let name = body
                    .get(2..2 + len)
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .ok_or_else(|| Error::Protocol("document name".into()))?;
                // Only documents both sides agreed on; anything else is ignored.
                if let (Some(doc), Some(state)) = (replicas.docs.get_mut(name), states.get_mut(name)) {
                    let msg = Message::decode(&body[2 + len..]).map_err(|e| Error::Protocol(e.to_string()))?;
                    doc.sync().receive_sync_message(state, msg).map_err(|e| Error::Protocol(e.to_string()))?;
                }
                n += 1;
            }
            Some((4, body)) => {
                tabs.push(parse::<SentTab>(body)?);
                n += 1;
            }
            Some((3, body)) if body.len() == 4 => {
                if u32::from_be_bytes([body[0], body[1], body[2], body[3]]) != n {
                    return Err(Error::Protocol("round count mismatch".into()));
                }
                return Ok(n);
            }
            _ => return Err(Error::Protocol("unexpected message".into())),
        }
    }
}
