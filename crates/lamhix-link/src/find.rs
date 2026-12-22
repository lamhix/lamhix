//! Finding devices on the local network: a question sent to everyone, answered only by the
//! one it is for.
//!
//! The question for a paired device names it by a hash of its key and a number that is new
//! each time, so others on the network can neither tell who is looked for nor recognise the
//! same device again.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};

use crate::keys::Key;

const FIND: &[u8; 5] = b"LMX1f";
const PAIR: &[u8; 5] = b"LMX1p";
const HERE: &[u8; 5] = b"LMX1h";
const NONCE: usize = 16;

type Nonce = [u8; NONCE];

/// Who is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted<'a> {
    /// The paired device with this key.
    Device(&'a Key),
    /// Any device that shows a pairing code.
    Pairing,
}

fn tag(key: &Key, nonce: &Nonce) -> [u8; 16] {
    let hash = Sha256::new()
        .chain_update(b"lamhix find")
        .chain_update(key)
        .chain_update(nonce)
        .finalize();
    hash[..16].try_into().expect("32 bytes")
}

fn question(wanted: Wanted, nonce: &Nonce) -> Vec<u8> {
    match wanted {
        Wanted::Device(key) => [&FIND[..], nonce, &tag(key, nonce)].concat(),
        // As long as the other, and longer than the answer.
        Wanted::Pairing => [&PAIR[..], nonce, &[0; 16]].concat(),
    }
}

/// The answer to `question`, if it is for this device: `pairing` while it shows a code.
pub fn answer(question: &[u8], me: &Key, pairing: bool, port: u16) -> Option<Vec<u8>> {
    let (kind, rest) = question.split_first_chunk::<5>()?;
    let (nonce, rest) = rest.split_first_chunk::<NONCE>()?;
    let for_me = match kind {
        FIND => rest == tag(me, nonce),
        PAIR => pairing && rest.len() == 16,
        _ => false,
    };
    for_me.then(|| [&HERE[..], nonce, &port.to_be_bytes()].concat())
}

fn read_answer(answer: &[u8], nonce: &Nonce) -> Option<u16> {
    let port = answer.strip_prefix(&HERE[..])?.strip_prefix(&nonce[..])?;
    Some(u16::from_be_bytes(port.try_into().ok()?)).filter(|port| *port != 0)
}

/// Everyone on each network this computer is on.
pub fn everyone(port: u16) -> Vec<SocketAddr> {
    let mut all: Vec<SocketAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) => v4.broadcast,
            if_addrs::IfAddr::V6(_) => None,
        })
        .map(|to| SocketAddr::from((to, port)))
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Ask `to` from the address `bind`, and collect who answers within `wait`. Looking for one
/// device, the first answer is enough.
pub fn find(
    wanted: Wanted,
    bind: Ipv4Addr,
    to: &[SocketAddr],
    wait: Duration,
) -> std::io::Result<Vec<SocketAddr>> {
    let mut nonce = Nonce::default();
    getrandom::fill(&mut nonce).map_err(|err| std::io::Error::other(err.to_string()))?;
    let question = question(wanted, &nonce);
    let socket = UdpSocket::bind((bind, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    let began = Instant::now();
    let mut asked = 0;
    let mut found = Vec::new();
    let mut buffer = [0; 64];
    while began.elapsed() < wait {
        // Twice, as one may be lost.
        if asked < 2 && began.elapsed() >= wait / 2 * asked {
            asked += 1;
            for to in to {
                if let Err(err) = socket.send_to(&question, to) {
                    log::debug!("could not ask {to}: {err}");
                }
            }
        }
        // An error may be about an earlier question (nobody listens there), not this read.
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        if let Some(port) = read_answer(&buffer[..n], &nonce) {
            let at = SocketAddr::new(from.ip(), port);
            if !found.contains(&at) {
                found.push(at);
            }
            if matches!(wanted, Wanted::Device(_)) {
                break;
            }
        }
    }
    Ok(found)
}

/// This computer's address on the network it reaches others through. Nothing is sent.
pub fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_device_asked_for_answers() {
        let (me, other) = ([1; 32], [2; 32]);
        let nonce = [9; NONCE];
        let ask = question(Wanted::Device(&me), &nonce);
        let said = answer(&ask, &me, false, 4000).unwrap();
        assert_eq!(read_answer(&said, &nonce), Some(4000));
        assert_eq!(read_answer(&said, &[8; NONCE]), None);
        assert_eq!(answer(&ask, &other, true, 4000), None);
        assert!(said.len() <= ask.len());
        assert_eq!(answer(b"LMX1f", &me, true, 4000), None);
        assert_eq!(answer(b"", &me, true, 4000), None);
    }

    #[test]
    fn pairing_is_answered_only_while_a_code_shows() {
        let ask = question(Wanted::Pairing, &[9; NONCE]);
        assert!(answer(&ask, &[1; 32], true, 1).is_some());
        assert!(answer(&ask, &[1; 32], false, 1).is_none());
    }

    #[test]
    fn asking_over_the_network() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = socket.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buffer = [0; 64];
            while let Ok((n, from)) = socket.recv_from(&mut buffer) {
                if let Some(said) = answer(&buffer[..n], &[1; 32], false, 4000) {
                    socket.send_to(&said, from).unwrap();
                }
            }
        });
        let wait = Duration::from_millis(1000);
        let found = find(Wanted::Device(&[1; 32]), Ipv4Addr::LOCALHOST, &[at], wait).unwrap();
        assert_eq!(found, ["127.0.0.1:4000".parse().unwrap()]);
        let wait = Duration::from_millis(300);
        assert!(
            find(Wanted::Pairing, Ipv4Addr::LOCALHOST, &[at], wait)
                .unwrap()
                .is_empty()
        );
    }
}
