// SPDX-License-Identifier: GPL-3.0-or-later
//! Automerge documents as the on-disk form of synced data (bookmarks, history, …): every
//! device can merge another device's copy without a server. A `Doc` is saved by appending
//! the changes since the last save to its file, and compacted when it is loaded.

use crate::storage::Storage;
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{
    ActorId, AutoCommit, LoadOptions, ObjId, ObjType, OnPartialLoad, ReadDoc, ScalarValue, Value,
};

/// Actor of the shared skeleton change: every device creates its document with the very same
/// first change (same actor, time and operations, so the same hash). Without it, two devices
/// that each created "items" would merge into two competing maps and one would vanish.
const SKELETON_ACTOR: &[u8] = b"ferrix-skeleton";

pub struct Doc {
    pub am: AutoCommit,
    file: String,
}

impl Clone for Doc {
    /// A copy that writes as a new actor (a fork), so the two never produce clashing changes.
    fn clone(&self) -> Self {
        let mut am = self.am.clone();
        Doc { am: am.fork(), file: self.file.clone() }
    }
}

impl std::fmt::Debug for Doc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Doc").field("file", &self.file).finish_non_exhaustive()
    }
}

impl Doc {
    /// A new document whose root holds `objects` (name and type), created by the shared
    /// skeleton change; later changes are this device's own (a random actor).
    pub fn new(file: impl Into<String>, objects: &[(&str, ObjType)]) -> Doc {
        let mut am = AutoCommit::new().with_actor(ActorId::from(SKELETON_ACTOR));
        for (name, kind) in objects {
            // A fresh document has no such key; failure here is impossible.
            let _ = am.put_object(automerge::ROOT, *name, *kind);
        }
        am.commit_with(CommitOptions::default().with_time(0));
        am.set_actor(ActorId::random());
        // The skeleton counts as saved: the first save writes it (save_incremental includes it).
        Doc { am, file: file.into() }
    }

    /// The document saved as `file`, if there is one. A file cut short (a crash mid-append)
    /// loads up to the last complete change. Compacts a file that has grown from appends.
    pub fn open(storage: &Storage, file: &str) -> Option<Doc> {
        let bytes = storage.load_bytes(file)?;
        let mut am = match AutoCommit::load_with_options(
            &bytes,
            LoadOptions::new().on_partial_load(OnPartialLoad::Ignore),
        ) {
            Ok(am) => am,
            Err(e) => {
                eprintln!("[crdt] {file} could not be read ({e}); keeping a copy");
                let _ = storage.rename(file, &format!("{file}.corrupt"));
                return None;
            }
        };
        let full = am.save();
        if bytes.len() > full.len() + full.len() / 2
            && let Err(e) = storage.save_bytes(file, full)
        {
            eprintln!("[crdt] could not compact {file}: {e}");
        }
        Some(Doc { am, file: file.into() })
    }

    /// Append what changed since the last save to the file (cheap: only the new changes); returns
    /// those changes, for the sync service.
    pub fn save(&mut self, storage: &Storage) -> Vec<u8> {
        let bytes = self.am.save_incremental();
        if !bytes.is_empty()
            && let Err(e) = storage.append_bytes(&self.file, bytes.clone())
        {
            eprintln!("[crdt] could not save {}: {e}", self.file);
        }
        bytes
    }

    /// The whole document (for the sync service), its open changes committed first: a copy that
    /// committed them itself would make a change the original then makes differently.
    pub fn full(&mut self) -> Vec<u8> {
        self.am.commit();
        self.am.clone().save()
    }

    /// Write the whole document now (migration: on disk before the old file is moved away).
    pub fn write_now(&mut self, storage: &Storage) -> std::io::Result<()> {
        let bytes = self.am.save();
        storage.write_now(&self.file, &bytes)
    }

    /// The root object `name` (made by the skeleton).
    pub fn root(&self, name: &str) -> ObjId {
        match self.am.get(automerge::ROOT, name) {
            Ok(Some((Value::Object(_), id))) => id,
            // Only a document from elsewhere could lack it; reads then come back empty.
            _ => automerge::ROOT,
        }
    }

    /// The map at `key` of `obj`, if there is one.
    pub fn map(&self, obj: &ObjId, key: &str) -> Option<ObjId> {
        match self.am.get(obj, key) {
            Ok(Some((Value::Object(ObjType::Map), id))) => Some(id),
            _ => None,
        }
    }

    pub fn str(&self, obj: &ObjId, key: &str) -> Option<String> {
        match self.am.get(obj, key) {
            Ok(Some((Value::Scalar(s), _))) => match s.as_ref() {
                ScalarValue::Str(t) => Some(t.to_string()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The largest number stored at `key`, over concurrent writes (so "last visit" never goes
    /// back when two devices wrote it at once). Counters read as their total.
    pub fn max_int(&self, obj: &ObjId, key: &str) -> Option<i64> {
        self.am
            .get_all(obj, key)
            .ok()?
            .into_iter()
            .filter_map(|(v, _)| v.as_i64())
            .max()
    }

    /// Map keys of `obj`.
    pub fn keys(&self, obj: &ObjId) -> Vec<String> {
        self.am.keys(obj).collect()
    }

    /// The strings of list `obj`, in order.
    pub fn strings(&self, obj: &ObjId) -> Vec<String> {
        (0..self.am.length(obj))
            .filter_map(|i| match self.am.get(obj, i) {
                Ok(Some((Value::Scalar(s), _))) => match s.as_ref() {
                    ScalarValue::Str(t) => Some(t.to_string()),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// Bring in another device's changes (its saved document). Returns whether anything changed.
    pub fn merge_bytes(&mut self, bytes: &[u8]) -> bool {
        let before = self.am.get_heads();
        if self.am.load_incremental(bytes).is_err() {
            return false;
        }
        self.am.get_heads() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separately_created_documents_share_their_root_objects() {
        let mut a = Doc::new("t", &[("items", ObjType::Map)]);
        let mut b = Doc::new("t", &[("items", ObjType::Map)]);
        let items = a.root("items");
        a.am.put(&items, "x", 1).unwrap();
        let items = b.root("items");
        b.am.put(&items, "y", 2).unwrap();
        let bytes = b.am.save();
        assert!(a.merge_bytes(&bytes));
        let mut keys = a.keys(&a.root("items"));
        keys.sort();
        assert_eq!(keys, ["x", "y"]);
    }
}
