// SPDX-License-Identifier: GPL-3.0-or-later
//! An encrypted connection between two Ferrix devices: a cleartext version header, a Noise
//! handshake, then length-prefixed encrypted messages.
//!
//! On the wire: the initiator sends `MAGIC`, its protocol version (u16, big endian) and the mode
//! (0 sync, 1 pairing; one port serves both); the responder answers with one status byte (0 = go on, 1 = unsupported version, followed by the
//! version it speaks). Then Noise frames: u16 length + ciphertext. A message (up to `MAX_MESSAGE`)
//! is its u32 length then its bytes, cut into Noise frames.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub const MAGIC: &[u8; 11] = b"FERRIX-SYNC";
pub const VERSION: u16 = 1;
/// The largest message either side accepts (a whole history document fits easily).
pub const MAX_MESSAGE: usize = 16 << 20;
/// Paired devices: both prove their long-term keys.
pub const NOISE_PAIRED: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
/// Pairing: also bound to the one-time secret from the QR code.
pub const NOISE_PAIRING: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const NOISE_FRAME: usize = 65535;
const TAG: usize = 16;
/// How long a silent peer is waited for, so a dropped connection ends instead of hanging.
pub const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The other side does not speak this protocol version (`theirs`).
    Version { theirs: u16 },
    /// Not a Ferrix device, or the handshake failed (wrong key, wrong pairing secret).
    Handshake(String),
    /// The other device is not paired with this one.
    NotPaired,
    /// A message larger than `MAX_MESSAGE`, or malformed.
    Protocol(String),
    /// The pairing secret is wrong, expired or used, or pairing was refused.
    Pairing(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "connection: {e}"),
            Error::Version { theirs } => write!(f, "the other device speaks sync version {theirs}, this one {VERSION}"),
            Error::Handshake(e) => write!(f, "handshake failed: {e}"),
            Error::NotPaired => write!(f, "this device is not paired"),
            Error::Protocol(e) => write!(f, "protocol: {e}"),
            Error::Pairing(e) => write!(f, "pairing: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<snow::Error> for Error {
    fn from(e: snow::Error) -> Self {
        Error::Handshake(e.to_string())
    }
}

/// A device's long-term key pair (X25519). The app keeps `private` safe (DPAPI, Android Keystore).
#[derive(Clone)]
pub struct Identity {
    pub private: Vec<u8>,
    pub public: Vec<u8>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({})", hex(&self.public))
    }
}

impl Identity {
    /// # Panics
    /// If the system has no random number source (it always has one).
    pub fn generate() -> Identity {
        let params = NOISE_PAIRED.parse().expect("valid Noise pattern");
        let kp = snow::Builder::new(params).generate_keypair().expect("system random numbers");
        Identity { private: kp.private, public: kp.public }
    }

    /// The pair as the app stored it.
    pub fn from_parts(private: Vec<u8>, public: Vec<u8>) -> Identity {
        Identity { private, public }
    }

    /// The device id other devices know this one by: its public key in hex.
    pub fn id(&self) -> String {
        hex(&self.public)
    }
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// An established, encrypted connection.
pub struct Channel {
    stream: TcpStream,
    noise: snow::TransportState,
    /// The other device's long-term public key.
    pub remote: Vec<u8>,
    /// Handshake hash (both sides have the same), for the pairing confirmation code.
    pub hash: Vec<u8>,
}

/// How a connection proves who it is.
pub enum Auth<'a> {
    /// Long-term keys; `trusted` says which remote keys may connect.
    Paired(&'a dyn Fn(&[u8]) -> bool),
    /// Pairing: the one-time secret both sides know (from the QR code).
    Pairing(&'a [u8; 32]),
}

fn frame_write(stream: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    let len = u16::try_from(data.len()).map_err(|_| io::Error::other("frame too long"))?;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(data)
}

fn frame_read(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 2];
    stream.read_exact(&mut len)?;
    let mut buf = vec![0u8; usize::from(u16::from_be_bytes(len))];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

fn builder<'a>(identity: &'a Identity, auth: &Auth<'a>, prologue: &'a [u8]) -> Result<snow::Builder<'a>, Error> {
    let pattern = match auth {
        Auth::Paired(_) => NOISE_PAIRED,
        Auth::Pairing(_) => NOISE_PAIRING,
    };
    let mut b = snow::Builder::new(pattern.parse()?).local_private_key(&identity.private)?.prologue(prologue)?;
    if let Auth::Pairing(secret) = auth {
        b = b.psk(3, secret)?;
    }
    Ok(b)
}

fn mode(auth: &Auth<'_>) -> u8 {
    match auth {
        Auth::Paired(_) => 0,
        Auth::Pairing(_) => 1,
    }
}

/// The header both sides hash into the handshake, so the version and mode cannot be altered.
fn prologue(version: u16, mode: u8) -> Vec<u8> {
    let mut p = MAGIC.to_vec();
    p.extend_from_slice(&version.to_be_bytes());
    p.push(mode);
    p
}

/// A connection that sent its header: the version is ours; `pairing` says which handshake follows.
pub struct Incoming {
    stream: TcpStream,
    pub pairing: bool,
}

impl Incoming {
    /// Reads the header of a new connection; refuses other protocol versions with a reason.
    pub fn read(mut stream: TcpStream) -> Result<Incoming, Error> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        let mut head = [0u8; 14];
        stream.read_exact(&mut head)?;
        if &head[..11] != MAGIC {
            return Err(Error::Handshake("not a Ferrix device".into()));
        }
        let theirs = u16::from_be_bytes([head[11], head[12]]);
        if theirs != VERSION {
            let mut answer = vec![1u8];
            answer.extend_from_slice(&VERSION.to_be_bytes());
            let _ = stream.write_all(&answer);
            return Err(Error::Version { theirs });
        }
        if head[13] > 1 {
            return Err(Error::Protocol("unknown mode".into()));
        }
        Ok(Incoming { stream, pairing: head[13] == 1 })
    }

    /// The handshake as the responder (`auth` must match `pairing`).
    pub fn accept(mut self, identity: &Identity, auth: &Auth<'_>) -> Result<Channel, Error> {
        if (mode(auth) == 1) != self.pairing {
            return Err(Error::Protocol("unexpected mode".into()));
        }
        self.stream.write_all(&[0])?;
        let pro = prologue(VERSION, mode(auth));
        let mut hs = builder(identity, auth, &pro)?.build_responder()?;
        let mut buf = vec![0u8; NOISE_FRAME];
        let msg = frame_read(&mut self.stream)?;
        hs.read_message(&msg, &mut buf)?;
        let n = hs.write_message(&[], &mut buf)?;
        frame_write(&mut self.stream, &buf[..n])?;
        let msg = frame_read(&mut self.stream)?;
        hs.read_message(&msg, &mut buf)?;
        Channel::finish(self.stream, hs, auth)
    }

    /// Who is calling (for logs and status).
    pub fn peer(&self) -> String {
        self.stream.peer_addr().map_or_else(|_| String::new(), |a| a.to_string())
    }
}

impl Channel {
    /// Connects as the initiator (`version` is ours; tests use others).
    pub fn connect(mut stream: TcpStream, identity: &Identity, auth: &Auth<'_>, version: u16) -> Result<Channel, Error> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        let pro = prologue(version, mode(auth));
        stream.write_all(&pro)?;
        let mut status = [0u8; 1];
        stream.read_exact(&mut status)?;
        if status[0] != 0 {
            let mut theirs = [0u8; 2];
            stream.read_exact(&mut theirs)?;
            return Err(Error::Version { theirs: u16::from_be_bytes(theirs) });
        }
        let mut hs = builder(identity, auth, &pro)?.build_initiator()?;
        let mut buf = vec![0u8; NOISE_FRAME];
        // XX: -> e, <- e ee s es, -> s se (psk3 adds the secret to the last message).
        let n = hs.write_message(&[], &mut buf)?;
        frame_write(&mut stream, &buf[..n])?;
        let msg = frame_read(&mut stream)?;
        hs.read_message(&msg, &mut buf)?;
        let n = hs.write_message(&[], &mut buf)?;
        frame_write(&mut stream, &buf[..n])?;
        Self::finish(stream, hs, auth)
    }

    /// Answers a connection as the responder. Refuses other protocol versions with a reason.
    pub fn accept(stream: TcpStream, identity: &Identity, auth: &Auth<'_>) -> Result<Channel, Error> {
        Incoming::read(stream)?.accept(identity, auth)
    }

    fn finish(stream: TcpStream, hs: snow::HandshakeState, auth: &Auth<'_>) -> Result<Channel, Error> {
        let remote = hs.get_remote_static().map(<[u8]>::to_vec).ok_or_else(|| Error::Handshake("no remote key".into()))?;
        if let Auth::Paired(trusted) = auth
            && !trusted(&remote)
        {
            return Err(Error::NotPaired);
        }
        let hash = hs.get_handshake_hash().to_vec();
        Ok(Channel { stream, noise: hs.into_transport_mode()?, remote, hash })
    }

    /// Sends one message (any length up to `MAX_MESSAGE`).
    pub fn send(&mut self, msg: &[u8]) -> Result<(), Error> {
        if msg.len() > MAX_MESSAGE {
            return Err(Error::Protocol(format!("message of {} bytes", msg.len())));
        }
        let len = u32::try_from(msg.len()).map_err(|_| Error::Protocol("too long".into()))?;
        let mut plain = len.to_be_bytes().to_vec();
        plain.extend_from_slice(msg);
        let mut out = vec![0u8; NOISE_FRAME];
        for chunk in plain.chunks(NOISE_FRAME - TAG) {
            let n = self.noise.write_message(chunk, &mut out)?;
            frame_write(&mut self.stream, &out[..n])?;
        }
        Ok(())
    }

    /// Receives one message. A message announced larger than `MAX_MESSAGE` ends the connection.
    pub fn recv(&mut self) -> Result<Vec<u8>, Error> {
        let mut buf = vec![0u8; NOISE_FRAME];
        let mut plain = Vec::new();
        let mut want = None;
        loop {
            let frame = frame_read(&mut self.stream)?;
            let n = self.noise.read_message(&frame, &mut buf).map_err(|e| Error::Protocol(e.to_string()))?;
            plain.extend_from_slice(&buf[..n]);
            if want.is_none() && plain.len() >= 4 {
                let len = u32::from_be_bytes([plain[0], plain[1], plain[2], plain[3]]) as usize;
                if len > MAX_MESSAGE {
                    return Err(Error::Protocol(format!("message of {len} bytes")));
                }
                want = Some(len + 4);
            }
            if let Some(w) = want {
                if plain.len() == w {
                    return Ok(plain.split_off(4));
                }
                if plain.len() > w {
                    return Err(Error::Protocol("message longer than announced".into()));
                }
            }
        }
    }

    /// The six-digit code both sides show while pairing (from the handshake, so a device in the
    /// middle would show a different one).
    pub fn confirmation_code(&self) -> String {
        let n = u32::from_be_bytes([self.hash[0], self.hash[1], self.hash[2], self.hash[3]]) % 1_000_000;
        format!("{n:06}")
    }

    /// How long `recv` waits (longer while a person confirms a pairing code).
    pub fn set_timeout(&self, wait: Duration) {
        let _ = self.stream.set_read_timeout(Some(wait));
    }

    /// Test only: a message header announcing `len` bytes, as a hostile peer could send.
    #[cfg(test)]
    pub fn send_header(&mut self, len: u32) -> Result<(), Error> {
        let mut out = vec![0u8; NOISE_FRAME];
        let n = self.noise.write_message(&len.to_be_bytes(), &mut out)?;
        frame_write(&mut self.stream, &out[..n])?;
        Ok(())
    }

    /// Ends the connection.
    pub fn close(self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}
