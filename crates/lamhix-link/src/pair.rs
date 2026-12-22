//! Pairing: one device shows six digits, they are typed on the other, and each then knows
//! the other's key.
//!
//! The connection is encrypted before this but could be to anyone. SPAKE2 turns the code
//! into a key only two sides with the same code share. Someone in between gets one guess
//! for each try and nothing to go on afterwards. The proofs also cover the connection's
//! hash, so what is proven is that both ends are the ends of this very connection.

use anyhow::{Context as _, Result, bail};
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::channel::{Channel, Message};
use crate::keys::{hex, unhex};

pub const DIGITS: usize = 6;

/// What a device says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub os: String,
    pub port: u16,
}

/// The code typed isn't the one shown.
#[derive(Debug)]
pub struct WrongCode;

impl std::fmt::Display for WrongCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("that isn't the code it shows")
    }
}
impl std::error::Error for WrongCode {}

pub fn new_code() -> Result<String> {
    let limit = 10u32.pow(DIGITS as u32);
    // Numbers past the last whole round would make some codes likelier.
    let whole = u32::MAX - u32::MAX % limit;
    loop {
        let mut bytes = [0; 4];
        getrandom::fill(&mut bytes).map_err(|err| anyhow::anyhow!("no random code: {err}"))?;
        let number = u32::from_ne_bytes(bytes);
        if number < whole {
            return Ok(format!("{:0DIGITS$}", number % limit));
        }
    }
}

struct Exchange {
    state: Spake2<Ed25519Group>,
    share: String,
}

fn start(code: &str) -> Exchange {
    let (state, share) = Spake2::<Ed25519Group>::start_symmetric(
        &Password::new(code.as_bytes()),
        &Identity::new(b"lamhix pair"),
    );
    Exchange {
        state,
        share: hex(&share),
    }
}

/// The key both sides get if their codes are the same.
fn shared(exchange: Exchange, theirs: &str) -> Result<Vec<u8>> {
    // Sent back to us, our own share would say nothing about the other side.
    anyhow::ensure!(exchange.share != theirs, "it repeated what we sent");
    let theirs = unhex(theirs).context("not a share")?;
    exchange
        .state
        .finish(&theirs)
        .map_err(|err| anyhow::anyhow!("not a share: {err:?}"))
}

fn proof(key: &[u8], role: &[u8], hash: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("any length");
    mac.update(role);
    mac.update(hash);
    mac
}

fn is_proof(key: &[u8], role: &[u8], hash: &[u8], tag: &str) -> bool {
    unhex(tag).is_some_and(|tag| proof(key, role, hash).verify_slice(&tag).is_ok())
}

fn own_proof(key: &[u8], role: &[u8], hash: &[u8], me: &About) -> Message {
    Message::Proof {
        tag: hex(&proof(key, role, hash).finalize().into_bytes()),
        name: me.name.clone(),
        os: me.os.clone(),
        port: me.port,
    }
}

const TYPED: &[u8] = b"typed";
const SHOWN: &[u8] = b"shown";

/// On the device where the code was typed. Returns who the other one is; it takes this one
/// in once it is told [`Message::Paired`].
pub fn typed(channel: &mut Channel, code: &str, me: &About) -> Result<About> {
    let exchange = start(code);
    channel.sender.send(&Message::Start {
        share: exchange.share.clone(),
    })?;
    let theirs = match channel.receiver.receive()? {
        Message::Start { share } => share,
        // It shows none any more.
        Message::WrongCode => return Err(WrongCode.into()),
        other => bail!("unexpected answer: {other:?}"),
    };
    let key = shared(exchange, &theirs)?;
    channel
        .sender
        .send(&own_proof(&key, TYPED, &channel.hash, me))?;
    match channel.receiver.receive()? {
        Message::Proof {
            tag,
            name,
            os,
            port,
        } if is_proof(&key, SHOWN, &channel.hash, &tag) => Ok(About { name, os, port }),
        Message::Proof { .. } | Message::WrongCode => Err(WrongCode.into()),
        other => bail!("unexpected answer: {other:?}"),
    }
}

/// On the device that shows the code. The caller has counted this try already.
pub fn shown(channel: &mut Channel, code: &str, me: &About) -> Result<About> {
    let Message::Start { share } = channel.receiver.receive()? else {
        bail!("it didn't start");
    };
    let exchange = start(code);
    channel.sender.send(&Message::Start {
        share: exchange.share.clone(),
    })?;
    let key = shared(exchange, &share)?;
    let Message::Proof {
        tag,
        name,
        os,
        port,
    } = channel.receiver.receive()?
    else {
        bail!("it gave no proof");
    };
    if !is_proof(&key, TYPED, &channel.hash, &tag) {
        channel.sender.send(&Message::WrongCode)?;
        return Err(WrongCode.into());
    }
    channel
        .sender
        .send(&own_proof(&key, SHOWN, &channel.hash, me))?;
    match channel.receiver.receive()? {
        Message::Paired => Ok(About { name, os, port }),
        other => bail!("it didn't finish: {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Purpose;
    use crate::channel::tests::pair;

    fn about(name: &str) -> About {
        About {
            name: name.into(),
            os: "linux".into(),
            port: 1,
        }
    }

    fn run(typed_code: &'static str, shown_code: &str) -> (Result<About>, Result<About>) {
        let (mut a, mut b) = pair(Purpose::Pair);
        let typing = std::thread::spawn(move || {
            let result = typed(&mut a, typed_code, &about("typed"));
            if result.is_ok() {
                a.sender.send(&Message::Paired).unwrap();
            }
            result
        });
        let shown = shown(&mut b, shown_code, &about("shown"));
        (typing.join().unwrap(), shown)
    }

    #[test]
    fn the_same_code_introduces_them() {
        let (typed, shown) = run("012345", "012345");
        assert_eq!(typed.unwrap(), about("shown"));
        assert_eq!(shown.unwrap(), about("typed"));
    }

    #[test]
    fn another_code_does_not() {
        let (typed, shown) = run("012345", "012346");
        assert!(typed.unwrap_err().is::<WrongCode>());
        assert!(shown.unwrap_err().is::<WrongCode>());
    }

    #[test]
    fn someone_in_between_who_passes_everything_on_gets_nowhere() {
        // Two connections, as someone in between would have, and the pairing passed along.
        let (mut a, mut middle_a) = pair(Purpose::Pair);
        let (mut middle_b, mut b) = pair(Purpose::Pair);
        let typing = std::thread::spawn(move || typed(&mut a, "123456", &about("a")));
        let showing = std::thread::spawn(move || shown(&mut b, "123456", &about("b")));
        middle_b
            .sender
            .send(&middle_a.receiver.receive().unwrap())
            .unwrap();
        middle_a
            .sender
            .send(&middle_b.receiver.receive().unwrap())
            .unwrap();
        middle_b
            .sender
            .send(&middle_a.receiver.receive().unwrap())
            .unwrap();
        assert_eq!(middle_b.receiver.receive().unwrap(), Message::WrongCode);
        assert!(showing.join().unwrap().unwrap_err().is::<WrongCode>());
        middle_a.sender.send(&Message::WrongCode).unwrap();
        assert!(typing.join().unwrap().is_err());
    }

    #[test]
    fn codes_are_six_digits() {
        for _ in 0..50 {
            let code = new_code().unwrap();
            assert_eq!(code.len(), DIGITS);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
