// SPDX-License-Identifier: GPL-3.0-or-later
//! Bookmarks and history edited on several devices at once, synced in any pattern, always end
//! up the same everywhere; deleted bookmarks stay deleted.

use ferrix_core::bookmarks::Bookmarks;
use ferrix_core::history::History;
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum BmOp {
    Add(u8),
    Remove(u8),
    Rename(u8, u8),
    Move(u8, u8),
    /// Device `.0` takes in device `.1`'s changes.
    Sync(u8, u8),
}

fn bm_op(devices: u8) -> impl Strategy<Value = (u8, BmOp)> {
    let op = prop_oneof![
        4 => (0u8..8).prop_map(BmOp::Add),
        2 => (0u8..8).prop_map(BmOp::Remove),
        2 => (0u8..8, 0u8..4).prop_map(|(a, b)| BmOp::Rename(a, b)),
        2 => (0u8..8, 0u8..8).prop_map(|(a, b)| BmOp::Move(a, b)),
        2 => (0..devices, 0..devices).prop_map(|(a, b)| BmOp::Sync(a, b)),
    ];
    (0..devices, op)
}

fn url(n: u8) -> String {
    format!("https://site{n}.test/")
}

fn pull_bm(devs: &mut [Bookmarks], to: usize, from: usize) {
    if to == from {
        return;
    }
    let bytes = devs[from].doc_mut().am.save();
    devs[to].doc_mut().merge_bytes(&bytes);
    devs[to].rebuild();
}

fn view(b: &Bookmarks) -> Vec<(String, String, String)> {
    b.items().iter().map(|i| (i.guid.clone(), i.url.clone(), i.title.clone())).collect()
}

/// Everyone takes in everyone's changes, twice (so changes made while rebuilding travel too).
fn mesh<T>(devs: &mut [T], pull: fn(&mut [T], usize, usize)) {
    for _ in 0..2 {
        for to in 0..devs.len() {
            for from in 0..devs.len() {
                pull(devs, to, from);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn bookmarks_converge(devices in 2u8..=3, ops in prop::collection::vec(bm_op(3), 1..40)) {
        let mut devs: Vec<Bookmarks> = (0..devices).map(|_| Bookmarks::default()).collect();
        let mut removed = Vec::new();
        for (d, op) in ops {
            let d = (d % devices) as usize;
            let b = &mut devs[d];
            match op {
                BmOp::Add(n) => { b.add(&format!("t{n}"), &url(n), None, i64::from(n)); }
                BmOp::Remove(n) => {
                    if let Some(g) = b.find_by_url(&url(n)).map(|x| x.guid.clone()) { removed.push(g); }
                    b.remove_url(&url(n));
                }
                BmOp::Rename(n, t) => {
                    if let Some(id) = b.find_by_url(&url(n)).map(|x| x.id) { b.update(id, &format!("r{t}"), &url(n)); }
                }
                BmOp::Move(n, to) => {
                    if let Some(id) = b.find_by_url(&url(n)).map(|x| x.id) { b.move_to(id, usize::from(to)); }
                }
                BmOp::Sync(a, from) => pull_bm(&mut devs, (a % devices) as usize, (from % devices) as usize),
            }
        }
        mesh(&mut devs, pull_bm);
        let first = view(&devs[0]);
        for d in &devs[1..] {
            prop_assert_eq!(&view(d), &first);
        }
        // One bookmark per address, and a removed bookmark never comes back.
        let mut urls: Vec<_> = first.iter().map(|x| x.1.clone()).collect();
        urls.sort();
        urls.dedup();
        prop_assert_eq!(urls.len(), first.len());
        for g in &removed {
            prop_assert!(first.iter().all(|x| &x.0 != g), "removed bookmark {} is back", g);
        }
    }
}

#[derive(Debug, Clone)]
enum HOp {
    Visit(u8, u8),
    Remove(u8),
    Clear,
    Sync(u8, u8),
}

fn h_op(devices: u8) -> impl Strategy<Value = (u8, HOp)> {
    let op = prop_oneof![
        6 => (0u8..8, 0u8..4).prop_map(|(a, t)| HOp::Visit(a, t)),
        2 => (0u8..8).prop_map(HOp::Remove),
        1 => Just(HOp::Clear),
        3 => (0..devices, 0..devices).prop_map(|(a, b)| HOp::Sync(a, b)),
    ];
    (0..devices, op)
}

fn pull_h(devs: &mut [History], to: usize, from: usize) {
    if to == from {
        return;
    }
    for (name, bytes) in devs[from].sync_docs() {
        devs[to].merge(&name, &bytes);
    }
    devs[to].rebuild();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn history_converges(devices in 2u8..=3, ops in prop::collection::vec(h_op(3), 1..50)) {
        let mut devs: Vec<History> = (0..devices).map(|_| History::default()).collect();
        let mut clock = ferrix_core::storage::now_ms();
        for (d, op) in ops {
            let d = (d % devices) as usize;
            clock += 1000;
            match op {
                HOp::Visit(n, t) => { devs[d].record_visit(&url(n), &format!("t{t}"), clock); }
                HOp::Remove(n) => { devs[d].remove(&[url(n)]); }
                HOp::Clear => devs[d].clear(),
                HOp::Sync(a, from) => pull_h(&mut devs, (a % devices) as usize, (from % devices) as usize),
            }
        }
        mesh(&mut devs, pull_h);
        let first: Vec<_> = devs[0].entries().to_vec();
        for d in &devs[1..] {
            prop_assert_eq!(d.entries(), &first[..]);
        }
    }
}
