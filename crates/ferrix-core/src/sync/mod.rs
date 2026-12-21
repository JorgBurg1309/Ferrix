// SPDX-License-Identifier: GPL-3.0-or-later
//! Device sync over the local network: encrypted connections between paired devices (`wire`),
//! pairing by QR code (`pairing`). No server: devices talk to each other directly.

pub mod engine;
pub mod hub;
pub mod pairing;
pub mod wire;

#[cfg(test)]
mod tests;
