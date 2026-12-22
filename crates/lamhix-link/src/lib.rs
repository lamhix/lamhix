//! Pairs computers on the same network and passes the text you copy between them: straight
//! from one to the other, encrypted, with no server or account.
//!
//! - [`keys`]: this computer's key and the devices it is paired with.
//! - [`channel`]: the encrypted connection and the messages on it.
//! - [`pair`]: getting to know a device by a six-digit code.
//! - [`find`]: finding devices on the network.
//! - [`Link`]: all of it running. Nothing listens on the network until a device is paired
//!   or a code is shown.

pub mod channel;
pub mod find;
pub mod keys;
pub mod pair;

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};

use channel::{Channel, Message, Purpose};
use find::Wanted;
pub use keys::Device;
use keys::{Store, hex, key_of};
use pair::About;
pub use pair::WrongCode;

/// Where Lamhix listens (TCP for connections, UDP for being found), unless it is taken.
pub const PORT: u16 = 25816;
/// Longer texts stay where they were copied.
pub const MAX_CHARS: usize = 100_000;
/// How long to look for the device whose code was typed.
const LOOK_FOR: Duration = Duration::from_secs(20);
/// A code is good for this long, and this many tries.
pub const CODE_LASTS: Duration = Duration::from_secs(5 * 60);
const CODE_TRIES: u32 = 5;
/// Copies kept for a device that isn't there, and for how long.
const WAITING: usize = 20;
const WAITING_LASTS: Duration = Duration::from_secs(24 * 60 * 60);
/// A quiet connection says something this often, and is given up after the longer time.
const PING: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(40);
/// Connections being opened at once: strangers can't take more than this.
const OPENING: usize = 16;

pub struct Config {
    /// The key and the paired devices.
    pub file: PathBuf,
    /// What other devices call this one.
    pub name: String,
    /// "windows", "macos" or "linux".
    pub os: String,
    /// All networks, or only this computer in tests.
    pub bind: Ipv4Addr,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A device came, went or changed, or the code did: look at them again.
    Changed,
    /// Text copied on a device, `age` seconds ago.
    Text {
        device: String,
        text: String,
        age: u64,
    },
    Paired(Device),
    /// The device removed this one, so it is no longer paired here either.
    Removed(Device),
}

/// The code this computer shows, and what to add where it isn't found by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    pub digits: String,
    pub address: Option<String>,
}

/// Why typing a code didn't work.
#[derive(Debug)]
pub enum JoinError {
    /// Not six digits, or not an address after them.
    NotACode,
    /// No device on the network shows a code.
    NobodyThere,
    WrongCode,
    Other(anyhow::Error),
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotACode => f.write_str("Type the six digits the other computer shows."),
            Self::NobodyThere => f.write_str(
                "No computer that shows a code was found. Check that both are on the same \
                 network, or do it the other way round: show the code here and type it there.",
            ),
            Self::WrongCode => f.write_str("That isn't the code the other computer shows."),
            Self::Other(err) => write!(f, "Could not connect: {err:#}"),
        }
    }
}

struct Connection {
    device: String,
    serial: u64,
    /// Dropping it ends the connection once everything is sent.
    messages: mpsc::Sender<Message>,
}

struct Shown {
    digits: String,
    until: Instant,
    tries: u32,
}

struct Waiting {
    id: u64,
    text: Arc<str>,
    copied: Instant,
}

struct Listening {
    port: u16,
    stop: Arc<AtomicBool>,
}

struct State {
    store: Store,
    /// Newest last. Two devices may call each other at once; both connections then work.
    connections: Vec<Connection>,
    waiting: HashMap<String, VecDeque<Waiting>>,
    code: Option<Shown>,
    listening: Option<Listening>,
    opening: usize,
    /// Goes up with everything that gets a number: connections and texts.
    serial: u64,
    /// Goes up when missing devices should be looked for at once.
    wakes: u64,
}

struct Inner {
    config: Config,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
    state: Mutex<State>,
    woken: Condvar,
}

/// The running service, until the app quits. Clones are the same one.
#[derive(Clone)]
pub struct Link(Arc<Inner>);

/// Names come from other computers: one short line.
fn clean(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    match name.trim() {
        "" => "Computer".into(),
        name => name.into(),
    }
}

/// "482 913 192.168.1.20" → the digits and the address. The port may be left out.
fn read_code(typed: &str) -> Option<(String, Option<SocketAddr>)> {
    let mut digits = String::new();
    let mut rest = typed.trim();
    while digits.len() < pair::DIGITS {
        let next = rest.chars().next()?;
        rest = &rest[next.len_utf8()..];
        match next.to_digit(10) {
            Some(_) => digits.push(next),
            None if next == ' ' || next == '-' => {}
            // The digits of an Arabic keyboard are digits too.
            None => {
                let value = match next {
                    '٠'..='٩' => next as u32 - '٠' as u32,
                    '۰'..='۹' => next as u32 - '۰' as u32,
                    _ => return None,
                };
                digits.push(char::from_digit(value, 10)?);
            }
        }
    }
    if rest.starts_with(|c: char| c.is_numeric()) {
        return None;
    }
    let address = match rest.trim() {
        "" => None,
        address => Some(
            address
                .parse()
                .or_else(|_| {
                    address
                        .parse::<IpAddr>()
                        .map(|ip| SocketAddr::new(ip, PORT))
                })
                .ok()?,
        ),
    };
    Some((digits, address))
}

impl Link {
    /// Start with the devices in `config.file`. `on_event` is called on other threads.
    pub fn start(config: Config, on_event: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        let store = Store::load(config.file.clone())?;
        let link = Self(Arc::new(Inner {
            config,
            on_event: Box::new(on_event),
            state: Mutex::new(State {
                store,
                connections: Vec::new(),
                waiting: HashMap::new(),
                code: None,
                listening: None,
                opening: 0,
                serial: 0,
                wakes: 0,
            }),
            woken: Condvar::new(),
        }));
        link.listen_if_needed();
        std::thread::Builder::new()
            .name("link: call".into())
            .spawn({
                let link = link.clone();
                move || link.call_missing()
            })?;
        Ok(link)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn tell(&self, event: Event) {
        (self.0.on_event)(event);
    }

    /// The paired devices, and whether each is connected.
    pub fn devices(&self) -> Vec<(Device, bool)> {
        let state = self.state();
        state
            .store
            .devices
            .iter()
            .map(|device| {
                let here = state.connections.iter().any(|c| c.device == device.id);
                (device.clone(), here)
            })
            .collect()
    }

    /// Look for missing devices now: something happened that makes it worth a try.
    pub fn wake(&self) {
        self.state().wakes += 1;
        self.0.woken.notify_all();
    }

    // ---- pairing -----------------------------------------------------------------------

    /// Show a new code: other devices can pair with this one until it runs out.
    pub fn show_code(&self) -> Result<Code> {
        let digits = pair::new_code()?;
        self.state().code = Some(Shown {
            digits: digits.clone(),
            until: Instant::now() + CODE_LASTS,
            tries: 0,
        });
        self.listen_if_needed();
        let Some(code) = self.code() else {
            self.hide_code();
            bail!("the network can't be used");
        };
        // Taken back when its time is up, if it is still the one shown.
        let link = Arc::downgrade(&self.0);
        std::thread::spawn(move || {
            std::thread::sleep(CODE_LASTS);
            if let Some(link) = link.upgrade().map(Self) {
                let same = matches!(&link.state().code, Some(shown) if shown.digits == digits);
                if same {
                    link.hide_code();
                }
            }
        });
        self.tell(Event::Changed);
        Ok(code)
    }

    /// The code shown now.
    pub fn code(&self) -> Option<Code> {
        let state = self.state();
        let port = state.listening.as_ref()?.port;
        let shown = state.code.as_ref()?;
        if shown.until <= Instant::now() {
            return None;
        }
        let ip = if self.0.config.bind.is_unspecified() {
            find::own_address()
        } else {
            Some(self.0.config.bind.into())
        };
        Some(Code {
            digits: shown.digits.clone(),
            address: ip.map(|ip| match port {
                PORT => ip.to_string(),
                _ => SocketAddr::new(ip, port).to_string(),
            }),
        })
    }

    pub fn hide_code(&self) {
        if self.state().code.take().is_some() {
            self.listen_if_needed();
            self.tell(Event::Changed);
        }
    }

    /// Pair with the device that shows the code in `typed`. Looks for it for up to
    /// [`LOOK_FOR`], or until `stop` is set.
    pub fn join(&self, typed: &str, stop: &AtomicBool) -> Result<Device, JoinError> {
        let (digits, address) = read_code(typed).ok_or(JoinError::NotACode)?;
        // Listening first, so the other device can call back from the start.
        let port = self.listen().map_err(JoinError::Other)?;
        let until = Instant::now() + LOOK_FOR;
        let result = loop {
            let result = self.join_at(&digits, address, port, stop);
            // The code may not be shown yet, or the system still asks the user whether this
            // app may use the network.
            let again = matches!(result, Err(JoinError::NobodyThere));
            if !again || stop.load(Ordering::Relaxed) || Instant::now() >= until {
                break result;
            }
        };
        self.listen_if_needed();
        result
    }

    fn join_at(
        &self,
        digits: &str,
        address: Option<SocketAddr>,
        port: u16,
        stop: &AtomicBool,
    ) -> Result<Device, JoinError> {
        let found = match address {
            Some(address) => vec![address],
            None => find::find(
                Wanted::Pairing,
                self.0.config.bind,
                &find::everyone(PORT),
                Duration::from_millis(1500),
            )
            .map_err(|err| JoinError::Other(err.into()))?,
        };
        let mut problem = JoinError::NobodyThere;
        for at in found {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            match self.join_one(digits, at, port) {
                Ok(device) => return Ok(device),
                Err(err) if err.is::<WrongCode>() => problem = JoinError::WrongCode,
                Err(err) if matches!(problem, JoinError::NobodyThere) => {
                    problem = JoinError::Other(err);
                }
                Err(_) => {}
            }
        }
        Err(problem)
    }

    fn join_one(&self, digits: &str, at: SocketAddr, port: u16) -> Result<Device> {
        let private = self.state().store.private;
        let stream = TcpStream::connect_timeout(&at, Duration::from_secs(4))?;
        let mut channel = channel::connect(stream, &private, Purpose::Pair, None)?;
        let about = pair::typed(&mut channel, digits, &self.about(port))?;
        let device = self.take_in(&channel, about, at.ip())?;
        channel.sender.send(&Message::Paired)?;
        self.talk_in_background(channel, device.id.clone(), at.ip());
        self.tell(Event::Paired(device.clone()));
        Ok(device)
    }

    fn about(&self, port: u16) -> About {
        About {
            name: self.0.config.name.clone(),
            os: self.0.config.os.clone(),
            port,
        }
    }

    /// Save a device that has just proven itself.
    fn take_in(&self, channel: &Channel, about: About, ip: IpAddr) -> Result<Device> {
        let mut state = self.state();
        if channel.remote == state.store.public {
            bail!("that is this computer's own code");
        }
        let device = Device {
            id: hex(&channel.remote),
            name: clean(&about.name),
            os: clean(&about.os),
            address: Some(SocketAddr::new(ip, about.port).to_string()),
        };
        let before = state.store.devices.clone();
        state.store.devices.retain(|d| d.id != device.id);
        state.store.devices.push(device.clone());
        if let Err(err) = state.store.save() {
            state.store.devices = before;
            return Err(err.context("could not save the device"));
        }
        // From now on it is one to look for.
        state.wakes += 1;
        self.0.woken.notify_all();
        Ok(device)
    }

    /// Stop being paired with a device, here and there.
    pub fn remove(&self, id: &str) {
        {
            let state = self.state();
            for connection in state.connections.iter().filter(|c| c.device == id) {
                let _ = connection.messages.send(Message::Forget);
            }
        }
        self.drop_device(id);
    }

    /// Forget a device; its connections end once what is under way is sent.
    fn drop_device(&self, id: &str) -> Option<Device> {
        let device = {
            let mut state = self.state();
            let ix = state.store.devices.iter().position(|d| d.id == id)?;
            let device = state.store.devices.remove(ix);
            state.connections.retain(|c| c.device != id);
            state.waiting.remove(id);
            if let Err(err) = state.store.save() {
                log::error!("could not save the paired devices: {err:#}");
            }
            device
        };
        log::info!("no longer paired with {}", device.name);
        self.listen_if_needed();
        self.tell(Event::Changed);
        Some(device)
    }

    // ---- texts -------------------------------------------------------------------------

    /// Send copied text to every paired device; one that is away gets it when it is back.
    pub fn send(&self, text: &str) {
        if text.chars().count() > MAX_CHARS {
            return;
        }
        let text: Arc<str> = text.into();
        let mut away = false;
        {
            let state = &mut *self.state();
            for device in &state.store.devices {
                state.serial += 1;
                let id = state.serial;
                let waiting = state.waiting.entry(device.id.clone()).or_default();
                waiting.push_back(Waiting {
                    id,
                    text: text.clone(),
                    copied: Instant::now(),
                });
                if waiting.len() > WAITING {
                    waiting.pop_front();
                }
                match state.connections.iter().rfind(|c| c.device == device.id) {
                    Some(connection) => {
                        let _ = connection.messages.send(Message::Text {
                            id,
                            age: 0,
                            text: text.to_string(),
                        });
                    }
                    None => away = true,
                }
            }
        }
        if away {
            self.wake();
        }
    }

    // ---- connections -------------------------------------------------------------------

    fn listen_if_needed(&self) {
        let needed = {
            let state = self.state();
            state.code.is_some() || !state.store.devices.is_empty()
        };
        if !needed {
            if let Some(listening) = self.state().listening.take() {
                listening.stop.store(true, Ordering::Relaxed);
                let ip = match self.0.config.bind {
                    bind if bind.is_unspecified() => Ipv4Addr::LOCALHOST,
                    bind => bind,
                };
                // Both wait for something to arrive: give them that.
                let _ = TcpStream::connect_timeout(
                    &(ip, listening.port).into(),
                    Duration::from_millis(500),
                );
                if let Ok(socket) = UdpSocket::bind((ip, 0)) {
                    let _ = socket.send_to(&[0], (ip, self.0.config.port));
                }
                log::info!("no longer listening for devices");
            }
        } else if let Err(err) = self.listen() {
            log::error!("can't listen for devices: {err:#}");
        }
    }

    /// Listen for devices, if it isn't already; returns the port.
    fn listen(&self) -> Result<u16> {
        let mut state = self.state();
        if let Some(listening) = &state.listening {
            return Ok(listening.port);
        }
        let Config { bind, port, .. } = self.0.config;
        let listener = TcpListener::bind((bind, port))
            .or_else(|_| TcpListener::bind((bind, 0)))
            .context("no port to listen on")?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::Builder::new()
            .name("link: listen".into())
            .spawn({
                let (link, stop) = (self.clone(), stop.clone());
                move || link.take_calls(&listener, &stop)
            })?;
        // Another Lamhix on this computer may have it. Devices then know the address.
        match UdpSocket::bind((bind, self.0.config.port)) {
            Ok(socket) => {
                let (link, stop) = (self.clone(), stop.clone());
                std::thread::Builder::new()
                    .name("link: answer".into())
                    .spawn(move || link.answer_questions(&socket, port, &stop))?;
            }
            Err(err) => log::warn!("devices can't find this computer by themselves: {err}"),
        }
        log::info!("listening for devices on port {port}");
        state.listening = Some(Listening { port, stop });
        Ok(port)
    }

    fn take_calls(&self, listener: &TcpListener, stop: &AtomicBool) {
        for stream in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(stream) = stream else {
                // Out of handles, say: not again at once.
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            {
                let mut state = self.state();
                if state.opening >= OPENING {
                    continue;
                }
                state.opening += 1;
            }
            let link = self.clone();
            std::thread::spawn(move || {
                let opened = link.take_call(stream);
                link.state().opening -= 1;
                match opened {
                    Ok(Some((channel, device, ip))) => link.talk(channel, device, ip),
                    Ok(None) => {}
                    Err(err) => log::debug!("a device's call ended: {err:#}"),
                }
            });
        }
    }

    /// Find out who calls. `None` if it isn't to be talked to.
    fn take_call(&self, stream: TcpStream) -> Result<Option<(Channel, String, IpAddr)>> {
        let ip = stream.peer_addr()?.ip();
        let private = self.state().store.private;
        let mut channel = channel::accept(stream, &private)?;
        let id = hex(&channel.remote);
        match channel.purpose {
            Purpose::Talk => {
                if self.state().store.device(&id).is_some() {
                    return Ok(Some((channel, id, ip)));
                }
                // It was removed here while it was away.
                channel.sender.send(&Message::Forget)?;
                // Until it has read that: closing at once could lose it.
                let _ = channel.receiver.receive();
                Ok(None)
            }
            Purpose::Pair => {
                let Some((digits, port)) = self.use_code() else {
                    channel.sender.send(&Message::WrongCode)?;
                    let _ = channel.receiver.receive();
                    return Ok(None);
                };
                let about = pair::shown(&mut channel, &digits, &self.about(port))
                    .inspect_err(|err| log::info!("pairing failed: {err:#}"))?;
                let device = self.take_in(&channel, about, ip)?;
                self.state().code = None;
                self.tell(Event::Paired(device));
                Ok(Some((channel, id, ip)))
            }
        }
    }

    /// The code, for one try. Counted before the try, so many at once don't get more.
    fn use_code(&self) -> Option<(String, u16)> {
        let mut state = self.state();
        let port = state.listening.as_ref()?.port;
        let shown = state.code.as_mut()?;
        if shown.until <= Instant::now() || shown.tries >= CODE_TRIES {
            return None;
        }
        shown.tries += 1;
        Some((shown.digits.clone(), port))
    }

    fn answer_questions(&self, socket: &UdpSocket, port: u16, stop: &AtomicBool) {
        let mut buffer = [0; 64];
        loop {
            let read = socket.recv_from(&mut buffer);
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // Windows reports an answer nobody waited for as an error here.
            let Ok((n, from)) = read else {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };
            let said = {
                let state = self.state();
                let public = state.store.public;
                find::answer(&buffer[..n], &public, state.code.is_some(), port)
            };
            if let Some(said) = said {
                let _ = socket.send_to(&said, from);
            }
        }
    }

    fn talk_in_background(&self, channel: Channel, device: String, ip: IpAddr) {
        let link = self.clone();
        std::thread::spawn(move || link.talk(channel, device, ip));
    }

    /// Everything a connection does until it ends.
    fn talk(&self, channel: Channel, device: String, ip: IpAddr) {
        let Channel {
            mut sender,
            mut receiver,
            ..
        } = channel;
        let (messages, to_send) = mpsc::channel::<Message>();
        let serial = {
            let state = &mut *self.state();
            // Removed in the meantime.
            if state.store.device(&device).is_none() {
                sender.close();
                return;
            }
            let _ = messages.send(Message::Hello {
                name: self.0.config.name.clone(),
                os: self.0.config.os.clone(),
                port: state.listening.as_ref().map_or(0, |l| l.port),
            });
            if let Some(waiting) = state.waiting.get_mut(&device) {
                waiting.retain(|w| w.copied.elapsed() < WAITING_LASTS);
                for text in waiting {
                    let _ = messages.send(Message::Text {
                        id: text.id,
                        age: text.copied.elapsed().as_secs(),
                        text: text.text.to_string(),
                    });
                }
            }
            state.serial += 1;
            state.connections.push(Connection {
                device: device.clone(),
                serial: state.serial,
                messages,
            });
            state.serial
        };
        let short = &device[..8.min(device.len())];
        log::info!("connected to {short}");
        let began = Instant::now();
        self.tell(Event::Changed);

        std::thread::spawn(move || {
            loop {
                let message = match to_send.recv_timeout(PING) {
                    Ok(message) => message,
                    Err(mpsc::RecvTimeoutError::Timeout) => Message::Ping,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if let Err(err) = sender.send(&message) {
                    log::debug!("sending failed: {err:#}");
                    break;
                }
            }
            sender.close();
        });

        let ended = self.listen_to(&mut receiver, &device, ip, serial);
        log::info!("connection to {short} ended: {ended:#}");
        self.state().connections.retain(|c| c.serial != serial);
        self.tell(Event::Changed);
        // Not when it ended at once, or two that don't get along would keep at it.
        if began.elapsed() > Duration::from_secs(10) {
            self.wake();
        }
    }

    /// Take what a device sends until the connection ends; returns why it did.
    fn listen_to(
        &self,
        receiver: &mut channel::Receiver,
        device: &str,
        ip: IpAddr,
        serial: u64,
    ) -> anyhow::Error {
        if let Err(err) = receiver.set_timeout(SILENCE) {
            return err;
        }
        loop {
            let message = match receiver.receive() {
                Ok(message) => message,
                Err(err) => return err,
            };
            // What it sent before it was removed here no longer counts.
            if self.state().store.device(device).is_none() {
                return anyhow!("it was removed");
            }
            match message {
                Message::Hello { name, os, port } => self.met(device, &name, &os, ip, port),
                Message::Text { id, age, text } => {
                    if text.chars().count() <= MAX_CHARS {
                        self.tell(Event::Text {
                            device: device.into(),
                            text,
                            age,
                        });
                    }
                    let state = self.state();
                    if let Some(this) = state.connections.iter().find(|c| c.serial == serial) {
                        let _ = this.messages.send(Message::Got { id });
                    }
                }
                Message::Got { id } => {
                    if let Some(waiting) = self.state().waiting.get_mut(device) {
                        waiting.retain(|w| w.id != id);
                    }
                }
                Message::Forget => {
                    if let Some(device) = self.drop_device(device) {
                        self.tell(Event::Removed(device));
                    }
                    return anyhow!("it removed this computer");
                }
                Message::Ping | Message::Other => {}
                other => return anyhow!("unexpected message: {other:?}"),
            }
        }
    }

    /// Keep what a device says of itself now.
    fn met(&self, id: &str, name: &str, os: &str, ip: IpAddr, port: u16) {
        {
            let mut state = self.state();
            let Some(device) = state.store.device(id) else {
                return;
            };
            let before = device.clone();
            device.name = clean(name);
            device.os = clean(os);
            if port != 0 {
                device.address = Some(SocketAddr::new(ip, port).to_string());
            }
            if *device == before {
                return;
            }
            if let Err(err) = state.store.save() {
                log::error!("could not save the paired devices: {err:#}");
            }
        }
        self.tell(Event::Changed);
    }

    /// Call a device; returns once it is connected.
    fn call(&self, device: &Device) -> Result<()> {
        let key = key_of(&device.id).context("no key")?;
        let private = self.state().store.private;
        let last: Option<SocketAddr> = device.address.as_deref().and_then(|a| a.parse().ok());
        let call = |at: SocketAddr| -> Result<()> {
            let stream = TcpStream::connect_timeout(&at, Duration::from_secs(2))?;
            let channel = channel::connect(stream, &private, Purpose::Talk, Some(&key))?;
            self.talk_in_background(channel, device.id.clone(), at.ip());
            Ok(())
        };
        if let Some(at) = last
            && call(at).is_ok()
        {
            return Ok(());
        }
        // It has another address now.
        let found = find::find(
            Wanted::Device(&key),
            self.0.config.bind,
            &find::everyone(PORT),
            Duration::from_millis(1500),
        )?;
        let at = found.first().context("not on this network")?;
        call(*at)
    }

    /// Keep calling paired devices that aren't connected: soon at first, then every minute.
    /// They call too when they start, so a minute is how long it takes at worst.
    fn call_missing(&self) {
        const PAUSES: [u64; 5] = [2, 5, 15, 30, 60];
        let mut tries = 0;
        let mut seen = 0;
        loop {
            let missing: Vec<Device> = {
                let state = self.state();
                if state.wakes != seen {
                    seen = state.wakes;
                    tries = 0;
                }
                let is_here = |d: &Device| state.connections.iter().any(|c| c.device == d.id);
                let devices = state.store.devices.iter();
                devices.filter(|d| !is_here(d)).cloned().collect()
            };
            for device in &missing {
                if let Err(err) = self.call(device) {
                    log::debug!("{} isn't there: {err:#}", device.name);
                }
            }
            let pause = Duration::from_secs(PAUSES[tries.min(PAUSES.len() - 1)]);
            tries += 1;
            let state = self.state();
            if state.wakes != seen {
                continue;
            }
            if state.store.devices.is_empty() {
                drop(self.0.woken.wait(state));
            } else {
                drop(self.0.woken.wait_timeout(state, pause));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Side {
        link: Link,
        events: mpsc::Receiver<Event>,
        dir: tempfile::TempDir,
    }

    fn start_in(dir: tempfile::TempDir, name: &str) -> Side {
        let (send, events) = mpsc::channel();
        let config = Config {
            file: dir.path().join("devices.json"),
            name: name.into(),
            os: "linux".into(),
            bind: Ipv4Addr::LOCALHOST,
            port: 0,
        };
        let link = Link::start(config, move |event| {
            let _ = send.send(event);
        })
        .unwrap();
        Side { link, events, dir }
    }

    fn side(name: &str) -> Side {
        start_in(tempfile::tempdir().unwrap(), name)
    }

    impl Side {
        fn wait<T>(&self, what: &str, mut is: impl FnMut(Event) -> Option<T>) -> T {
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                let left = until.saturating_duration_since(Instant::now());
                match self.events.recv_timeout(left) {
                    Ok(event) => {
                        if let Some(found) = is(event) {
                            return found;
                        }
                    }
                    Err(_) => panic!("no {what}"),
                }
            }
        }

        fn text(&self) -> String {
            self.wait("text", |event| match event {
                Event::Text { text, .. } => Some(text),
                _ => None,
            })
        }

        fn until(&self, what: &str, is: impl Fn(&Link) -> bool) {
            let until = Instant::now() + Duration::from_secs(10);
            while !is(&self.link) {
                assert!(Instant::now() < until, "never {what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn connected(&self) {
            self.until("connected", |link| {
                link.devices().iter().any(|(_, here)| *here)
            });
        }
    }

    fn typed(code: &Code) -> String {
        format!("{} {}", code.digits, code.address.as_deref().unwrap())
    }

    fn paired() -> (Side, Side) {
        let (a, b) = (side("A"), side("B\nx"));
        let code = a.link.show_code().unwrap();
        let device = b.link.join(&typed(&code), &AtomicBool::new(false)).unwrap();
        assert_eq!(device.name, "A");
        let device = a.wait("pairing", |event| match event {
            Event::Paired(device) => Some(device),
            _ => None,
        });
        // One line, whatever it calls itself.
        assert_eq!(device.name, "Bx");
        // A code is for one device.
        assert_eq!(a.link.code(), None);
        a.connected();
        b.connected();
        (a, b)
    }

    #[test]
    fn looking_for_a_code_can_be_stopped() {
        let a = side("a");
        let began = Instant::now();
        let result = a.link.join("482 913", &AtomicBool::new(true));
        assert!(matches!(result, Err(JoinError::NobodyThere)));
        assert!(began.elapsed() < LOOK_FOR / 2);
    }

    #[test]
    fn texts_go_both_ways() {
        let (a, b) = paired();
        a.link.send("from a");
        assert_eq!(b.text(), "from a");
        b.link.send("من ب");
        assert_eq!(a.text(), "من ب");
        // Taken: nothing left to send again.
        a.until("taken", |link| {
            link.state().waiting.values().all(VecDeque::is_empty)
        });
    }

    #[test]
    fn a_device_that_was_away_gets_what_it_missed() {
        let (a, b) = paired();
        let id = b.link.devices()[0].0.id.clone();
        // B goes: nothing answers where it was, and its connections end. In this order, or
        // it would still tell A that it no longer knows it.
        let Side { link, dir, .. } = b;
        if let Some(listening) = &link.state().listening {
            listening.stop.store(true, Ordering::Relaxed);
        }
        let port = link.state().listening.as_ref().unwrap().port;
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {}
        while link.state().opening > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        {
            let mut state = link.state();
            state.store.devices.clear();
            state.connections.clear();
        }
        a.until("alone", |link| link.devices().iter().all(|(_, here)| !here));
        a.link.send("one");
        a.link.send("two");
        // Back, with another port.
        let b = start_in(dir, "B");
        assert_eq!(b.link.devices()[0].0.id, id);
        assert_eq!(b.text(), "one");
        assert_eq!(b.text(), "two");
    }

    #[test]
    fn a_wrong_code_is_refused_and_five_end_it() {
        let (a, b) = (side("A"), side("B"));
        let code = a.link.show_code().unwrap();
        let address = code.address.clone().unwrap();
        let wrong = match code.digits.as_str() {
            "000000" => "111111",
            _ => "000000",
        };
        for _ in 0..CODE_TRIES {
            let result = b
                .link
                .join(&format!("{wrong} {address}"), &AtomicBool::new(false));
            assert!(matches!(result, Err(JoinError::WrongCode)), "{result:?}");
        }
        // Now not even the right one.
        let result = b.link.join(&typed(&code), &AtomicBool::new(false));
        assert!(matches!(result, Err(JoinError::WrongCode)), "{result:?}");
        assert!(a.link.devices().is_empty() && b.link.devices().is_empty());
        assert!(!b.dir.path().join("devices.json").exists());
    }

    #[test]
    fn removing_a_device_removes_it_there_too() {
        let (a, b) = paired();
        let id = a.link.devices()[0].0.id.clone();
        a.link.remove(&id);
        b.wait("removal", |event| match event {
            Event::Removed(device) => Some(device),
            _ => None,
        });
        assert!(a.link.devices().is_empty() && b.link.devices().is_empty());
        // With no devices nothing listens.
        assert!(a.link.state().listening.is_none());
        assert!(b.link.state().listening.is_none());
    }

    #[test]
    fn a_device_removed_while_away_finds_out_when_it_calls() {
        let (a, b) = paired();
        // A forgets B without a word.
        a.link.state().store.devices.clear();
        b.link.state().connections.clear();
        b.link.wake();
        b.wait("removal", |event| match event {
            Event::Removed(device) => Some(device),
            _ => None,
        });
        assert!(b.link.devices().is_empty());
    }

    #[test]
    fn nothing_listens_before_it_is_needed() {
        let a = side("A");
        assert!(a.link.state().listening.is_none());
        a.link.show_code().unwrap();
        assert!(a.link.state().listening.is_some());
        a.link.hide_code();
        assert!(a.link.state().listening.is_none());
    }

    #[test]
    fn its_own_code_is_no_other_device() {
        let a = side("A");
        let code = a.link.show_code().unwrap();
        assert!(a.link.join(&typed(&code), &AtomicBool::new(false)).is_err());
        assert!(a.link.devices().is_empty());
    }

    #[test]
    fn codes_as_people_type_them() {
        let read = |typed| read_code(typed).map(|(d, a)| (d, a.map(|a| a.to_string())));
        assert_eq!(read(" 482 913 "), Some(("482913".into(), None)));
        assert_eq!(read("482-913"), Some(("482913".into(), None)));
        assert_eq!(read("٤٨٢ ٩١٣"), Some(("482913".into(), None)));
        assert_eq!(
            read("482913 192.168.1.20"),
            Some(("482913".into(), Some(format!("192.168.1.20:{PORT}"))))
        );
        assert_eq!(
            read("482913 10.0.0.2:4000"),
            Some(("482913".into(), Some("10.0.0.2:4000".into())))
        );
        for wrong in ["", "48291", "4829131", "hello", "482913 there"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
