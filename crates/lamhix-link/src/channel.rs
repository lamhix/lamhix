//! The encrypted connection: Noise XX over TCP. Both sides prove their key while it opens,
//! and everything after is encrypted for this connection only.
//!
//! On the wire each part is a length (two bytes) and that many encrypted bytes. A message
//! starts with its whole length and may take several parts.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use snow::StatelessTransportState;

use crate::files::Entry;
use crate::keys::Key;

const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
/// Both sides must agree on it, so an incompatible version doesn't connect at all.
const PROLOGUE: &[u8] = b"lamhix link 1";
const HANDSHAKE: Duration = Duration::from_secs(8);
/// And for all of it, pairing too: a stranger who sends a byte now and then would hold a
/// place forever.
const OPEN_BY: Duration = Duration::from_secs(30);
/// Noise's limit for one part, and the bytes its proof takes of it.
const PART: usize = 65535;
const TAG: usize = 16;
/// The longest message taken: the longest text, written as JSON.
const MAX: usize = 1 << 20;
/// Images and files go in pieces of this many bytes, which aren't JSON: they start with a
/// zero, then the token, the file, and where in it.
pub const PIECE: usize = 256 << 10;
const PIECE_START: usize = 1 + 8 + 4 + 8;

/// What a connection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Talk,
    Pair,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Hello {
        name: String,
        os: String,
        /// Where it listens, to be called back.
        port: u16,
    },
    /// Copied text, and how many seconds ago (the clocks may differ).
    Text {
        id: u64,
        age: u64,
        text: String,
    },
    /// A copied image of this many bytes (PNG), to be asked for.
    Image {
        id: u64,
        age: u64,
        token: u64,
        bytes: u64,
    },
    /// Copied files, to be asked for when they are pasted.
    Files {
        id: u64,
        age: u64,
        token: u64,
        /// Of the first few.
        names: Vec<String>,
        count: usize,
        /// Not known when there is a folder among them.
        bytes: Option<u64>,
    },
    /// What is in the files with this token, from the one with this number on?
    List {
        token: u64,
        from: usize,
    },
    Listing {
        token: u64,
        from: usize,
        entries: Vec<Entry>,
        last: bool,
    },
    /// A piece of a file, please; the answer is a `Piece`.
    Ask {
        token: u64,
        file: u32,
        at: u64,
    },
    #[serde(skip)]
    Piece {
        token: u64,
        file: u32,
        at: u64,
        data: Vec<u8>,
    },
    /// It can't be had.
    Gone {
        token: u64,
        why: String,
    },
    /// Part of a longer text between the apps, which the link doesn't look into.
    Note {
        text: String,
        last: bool,
    },
    /// The copy with this id arrived.
    Got {
        id: u64,
    },
    Ping,
    /// "We aren't paired": forget me.
    Forget,
    /// Pairing: see `pair`.
    Start {
        share: String,
    },
    Proof {
        tag: String,
        name: String,
        os: String,
        port: u16,
    },
    WrongCode,
    Paired,
    /// From a newer version.
    #[serde(other)]
    Other,
}

pub struct Sender {
    stream: Arc<TcpStream>,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
}

pub struct Receiver {
    stream: Arc<TcpStream>,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
    /// While it is not known whether to talk to the other side at all.
    until: Option<Instant>,
}

/// An open connection; `remote` has proven to hold that key, nothing more.
pub struct Channel {
    pub sender: Sender,
    pub receiver: Receiver,
    pub remote: Key,
    /// Differs for every connection and pair of keys, and is the same on both ends.
    pub hash: Vec<u8>,
    pub purpose: Purpose,
}

fn write_part(mut stream: &TcpStream, part: &[u8]) -> Result<()> {
    let mut data = Vec::with_capacity(part.len() + 2);
    data.extend((part.len() as u16).to_be_bytes());
    data.extend(part);
    stream.write_all(&data)?;
    Ok(())
}

/// Fill `buffer`, by `until` if there is such a time.
fn read_all(mut stream: &TcpStream, mut buffer: &mut [u8], until: Option<Instant>) -> Result<()> {
    while !buffer.is_empty() {
        if let Some(until) = until {
            let left = until.saturating_duration_since(Instant::now());
            ensure!(!left.is_zero(), "it took too long");
            stream.set_read_timeout(Some(left.min(HANDSHAKE)))?;
        }
        match stream.read(buffer) {
            Ok(0) => bail!("it hung up"),
            Ok(n) => buffer = &mut buffer[n..],
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

fn read_part(stream: &TcpStream, until: Option<Instant>) -> Result<Vec<u8>> {
    let mut length = [0; 2];
    read_all(stream, &mut length, until)?;
    let mut part = vec![0; u16::from_be_bytes(length) as usize];
    read_all(stream, &mut part, until)?;
    Ok(part)
}

/// Open a connection as the one who called. With `expected`, only that device will do, and
/// anyone else doesn't learn who called.
pub fn connect(
    stream: TcpStream,
    private: &Key,
    purpose: Purpose,
    expected: Option<&Key>,
) -> Result<Channel> {
    let until = Instant::now() + OPEN_BY;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(HANDSHAKE))?;
    let mut noise = snow::Builder::new(PATTERN.parse()?)
        .prologue(PROLOGUE)?
        .local_private_key(private)?
        .build_initiator()?;
    let mut buffer = vec![0; PART];
    let n = noise.write_message(&[], &mut buffer)?;
    write_part(&stream, &buffer[..n])?;
    noise.read_message(&read_part(&stream, Some(until))?, &mut buffer)?;
    let remote = noise.get_remote_static().context("no key")?;
    if let Some(expected) = expected {
        ensure!(remote == expected, "another device answered");
    }
    let say: &[u8] = match purpose {
        Purpose::Talk => b"talk",
        Purpose::Pair => b"pair",
    };
    let n = noise.write_message(say, &mut buffer)?;
    write_part(&stream, &buffer[..n])?;
    finish(stream, noise, purpose, until)
}

/// Open a connection someone else made.
pub fn accept(stream: TcpStream, private: &Key) -> Result<Channel> {
    accept_by(stream, private, Instant::now() + OPEN_BY)
}

fn accept_by(stream: TcpStream, private: &Key, until: Instant) -> Result<Channel> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(HANDSHAKE))?;
    let mut noise = snow::Builder::new(PATTERN.parse()?)
        .prologue(PROLOGUE)?
        .local_private_key(private)?
        .build_responder()?;
    let mut buffer = vec![0; PART];
    noise.read_message(&read_part(&stream, Some(until))?, &mut buffer)?;
    let n = noise.write_message(&[], &mut buffer)?;
    write_part(&stream, &buffer[..n])?;
    let n = noise.read_message(&read_part(&stream, Some(until))?, &mut buffer)?;
    let purpose = match &buffer[..n] {
        b"talk" => Purpose::Talk,
        b"pair" => Purpose::Pair,
        _ => bail!("it asked for something this version doesn't know"),
    };
    finish(stream, noise, purpose, until)
}

fn finish(
    stream: TcpStream,
    noise: snow::HandshakeState,
    purpose: Purpose,
    until: Instant,
) -> Result<Channel> {
    let remote = noise
        .get_remote_static()
        .and_then(|key| key.try_into().ok())
        .context("no key")?;
    let hash = noise.get_handshake_hash().to_vec();
    let noise = Arc::new(noise.into_stateless_transport_mode()?);
    // One for both, not `try_clone`: on Windows a clone sometimes doesn't know that it is
    // connected, and then can't end the connection.
    let stream = Arc::new(stream);
    Ok(Channel {
        sender: Sender {
            stream: stream.clone(),
            noise: noise.clone(),
            nonce: 0,
        },
        receiver: Receiver {
            stream,
            noise,
            nonce: 0,
            until: Some(until),
        },
        remote,
        hash,
        purpose,
    })
}

impl Sender {
    pub fn send(&mut self, message: &Message) -> Result<()> {
        let mut data = vec![0; 4];
        match message {
            Message::Piece {
                token,
                file,
                at,
                data: piece,
            } => {
                data.reserve(PIECE_START + piece.len());
                data.push(0);
                data.extend(token.to_be_bytes());
                data.extend(file.to_be_bytes());
                data.extend(at.to_be_bytes());
                data.extend(piece);
            }
            message => serde_json::to_writer(&mut data, message)?,
        }
        let length = data.len() - 4;
        ensure!(length <= MAX, "too long to send");
        data[..4].copy_from_slice(&(length as u32).to_be_bytes());
        let mut buffer = vec![0; PART];
        for part in data.chunks(PART - TAG) {
            let n = self.noise.write_message(self.nonce, part, &mut buffer)?;
            self.nonce += 1;
            write_part(&self.stream, &buffer[..n])?;
        }
        Ok(())
    }

    /// Nothing more is sent. The receiver goes on: ending a connection while the other side
    /// is still sending takes from it what it has not read yet.
    pub fn finish(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Write);
    }

    /// End the connection, for the receiver too.
    pub fn close(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

impl Receiver {
    /// From now on it may take as long as it likes, but not be quiet for longer than this.
    pub fn set_timeout(&mut self, timeout: Duration) -> Result<()> {
        self.until = None;
        self.stream.set_read_timeout(Some(timeout))?;
        Ok(())
    }

    fn part(&mut self) -> Result<Vec<u8>> {
        let part = read_part(&self.stream, self.until)?;
        let mut buffer = vec![0; part.len()];
        let n = self.noise.read_message(self.nonce, &part, &mut buffer)?;
        self.nonce += 1;
        ensure!(n > 0, "an empty part");
        buffer.truncate(n);
        Ok(buffer)
    }

    /// Wait for the next message.
    pub fn receive(&mut self) -> Result<Message> {
        let mut data = self.part()?;
        ensure!(data.len() > 4, "a message without a start");
        let length = u32::from_be_bytes(data[..4].try_into()?) as usize;
        ensure!(length <= MAX, "a message of {length} bytes");
        data.drain(..4);
        while data.len() < length {
            data.extend(self.part()?);
        }
        ensure!(data.len() == length, "a message longer than it said");
        if data.first() == Some(&0) {
            ensure!(data.len() >= PIECE_START, "a piece without a start");
            let piece = data.split_off(PIECE_START);
            return Ok(Message::Piece {
                token: u64::from_be_bytes(data[1..9].try_into()?),
                file: u32::from_be_bytes(data[9..13].try_into()?),
                at: u64::from_be_bytes(data[13..21].try_into()?),
                data: piece,
            });
        }
        Ok(serde_json::from_slice(&data)?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::net::TcpListener;

    use super::*;

    pub fn keypair() -> (Key, Key) {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::keys::Store::load(dir.path().join("x")).unwrap();
        (store.private, store.public)
    }

    pub fn streams() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let there = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (there, listener.accept().unwrap().0)
    }

    /// Both ends of a connection, and the keys they opened it with.
    pub fn pair(purpose: Purpose) -> (Channel, Channel) {
        let ((a, _), (b, _)) = (keypair(), keypair());
        let (there, here) = streams();
        let caller = std::thread::spawn(move || connect(there, &a, purpose, None).unwrap());
        let called = accept(here, &b).unwrap();
        (caller.join().unwrap(), called)
    }

    #[test]
    fn messages_arrive_whole_both_ways() {
        let (mut a, mut b) = pair(Purpose::Talk);
        assert_eq!(a.hash, b.hash);
        assert_eq!(b.purpose, Purpose::Talk);
        // Longer than one part, and not only Latin.
        let text = "مرحبا \u{1} 😀\n".repeat(12_000);
        for id in 0..3 {
            let sent = Message::Text {
                id,
                age: 0,
                text: text.clone(),
            };
            let long = sent.clone();
            let sending = std::thread::spawn(move || {
                a.sender.send(&long).unwrap();
                a
            });
            assert_eq!(b.receiver.receive().unwrap(), sent);
            a = sending.join().unwrap();
            b.sender.send(&Message::Got { id }).unwrap();
            assert_eq!(a.receiver.receive().unwrap(), Message::Got { id });
        }
    }

    #[test]
    fn a_message_from_a_newer_version_is_no_error() {
        let message: Message = serde_json::from_str(r#"{"type":"hologram","id":3}"#).unwrap();
        assert_eq!(message, Message::Other);
    }

    #[test]
    fn only_the_expected_device_will_do() {
        let ((a, _), (b, _), (_, other)) = (keypair(), keypair(), keypair());
        let (there, here) = streams();
        let called = std::thread::spawn(move || accept(here, &b).is_err());
        assert!(connect(there, &a, Purpose::Talk, Some(&other)).is_err());
        assert!(called.join().unwrap());
    }

    #[test]
    fn a_stranger_cannot_hold_a_place_by_being_slow() {
        let (b, _) = keypair();
        let (mut there, here) = streams();
        // A long part, a byte at a time: never quiet, never done.
        std::thread::spawn(move || {
            while there.write_all(&[1]).is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let began = Instant::now();
        assert!(accept_by(here, &b, began + Duration::from_millis(300)).is_err());
        assert!(began.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_changed_byte_ends_the_connection() {
        use std::io::{Read as _, Write as _};
        let ((a, _), (b, _)) = (keypair(), keypair());
        let (there, mut middle_a) = streams();
        let (mut middle_b, here) = streams();
        // Someone in the middle who passes the opening on, then changes a byte.
        std::thread::spawn({
            let (mut from, mut to) = (middle_b.try_clone().unwrap(), middle_a.try_clone().unwrap());
            move || std::io::copy(&mut from, &mut to)
        });
        std::thread::spawn(move || {
            let mut part = 0;
            loop {
                let mut length = [0; 2];
                if middle_a.read_exact(&mut length).is_err() {
                    return;
                }
                let mut data = vec![0; u16::from_be_bytes(length) as usize];
                middle_a.read_exact(&mut data).unwrap();
                part += 1;
                // The opening's first and third part, then the message.
                if part == 3 {
                    data[5] ^= 1;
                }
                middle_b.write_all(&length).unwrap();
                middle_b.write_all(&data).unwrap();
            }
        });
        let caller = std::thread::spawn(move || {
            let mut channel = connect(there, &a, Purpose::Talk, None).unwrap();
            channel.sender.send(&Message::Ping).unwrap();
            channel
        });
        let mut called = accept(here, &b).unwrap();
        assert!(called.receiver.receive().is_err());
        drop(caller.join());
    }
}
