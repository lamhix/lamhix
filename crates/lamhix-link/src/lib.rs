//! Pairs computers on the same network and passes what you copy between them: straight
//! from one to the other, encrypted, with no server or account.
//!
//! - [`keys`]: this computer's key and the devices it is paired with.
//! - [`channel`]: the encrypted connection and the messages on it.
//! - [`pair`]: getting to know a device by a six-digit code.
//! - [`find`]: finding devices on the network.
//! - [`files`]: which files are offered, and how they are named on the other side.
//! - [`transfer`]: images and files, piece by piece.
//! - [`Link`]: all of it running. Nothing listens on the network until a device is paired
//!   or a code is shown.

pub mod channel;
pub mod files;
pub mod find;
pub mod keys;
pub mod pair;
pub mod transfer;

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail, ensure};

use channel::{Channel, Message, Purpose};
use files::Offers;
use find::Wanted;
pub use keys::Device;
use keys::{Store, hex, key_of};
use pair::About;
pub use pair::WrongCode;
pub use transfer::Stopped;

/// Where Lamhix listens (TCP for connections, UDP for being found), unless it is taken.
pub const PORT: u16 = 25816;
/// Longer texts stay where they were copied.
pub const MAX_CHARS: usize = 100_000;
/// Larger images stay where they were copied; copied as a file they can still go.
pub const MAX_IMAGE: usize = 40 << 20;
/// The longest note between the apps, in bytes, and what goes in one message.
pub const MAX_NOTE: usize = 64 << 20;
const NOTE_PART: usize = 100_000;
/// Names sent with copied files, to show before they are asked for.
const NAMES: usize = 50;
/// How long to look for the device whose code was typed.
const LOOK_FOR: Duration = Duration::from_secs(20);
/// A code is good for this long, and this many tries. The same where it is typed: everyone
/// who says they show one gets a guess at what was typed.
pub const CODE_LASTS: Duration = Duration::from_secs(5 * 60);
const CODE_TRIES: u32 = 5;
/// Copies kept for a device that isn't there, and for how long.
const WAITING: usize = 20;
/// And of the images among them, at most this many bytes.
const WAITING_BYTES: usize = 100 << 20;
const WAITING_LASTS: Duration = Duration::from_secs(24 * 60 * 60);
/// A quiet connection says something this often, and is given up after the longer time.
const PING: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(40);
/// How long the other side has to end a connection that is over here.
const GOODBYE: Duration = Duration::from_secs(3);
/// Connections being opened at once: strangers can't take more than this.
const OPENING: usize = 16;
/// Questions a device may have open.
const ASKS: usize = 1024;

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
    /// An image copied on a device, as PNG.
    Image {
        device: String,
        png: Vec<u8>,
        age: u64,
    },
    /// Files copied on a device: [`Link::fetch`] gets them.
    Files {
        device: String,
        token: u64,
        /// Of the first few of `count`.
        names: Vec<String>,
        count: usize,
        bytes: Option<u64>,
        age: u64,
    },
    /// What [`Link::send_note`] sent there.
    Note {
        device: String,
        text: String,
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

/// Something copied, on its way to a device.
struct Waiting {
    id: u64,
    copy: Copied,
    copied: Instant,
}

#[derive(Clone)]
enum Copied {
    Text(Arc<str>),
    Image {
        token: u64,
        png: Arc<Vec<u8>>,
    },
    Files {
        token: u64,
        names: Vec<String>,
        count: usize,
        bytes: Option<u64>,
    },
}

impl Waiting {
    fn message(&self) -> Message {
        let (id, age) = (self.id, self.copied.elapsed().as_secs());
        match self.copy.clone() {
            Copied::Text(text) => Message::Text {
                id,
                age,
                text: text.to_string(),
            },
            Copied::Image { token, png } => Message::Image {
                id,
                age,
                token,
                bytes: png.len() as u64,
            },
            Copied::Files {
                token,
                names,
                count,
                bytes,
            } => Message::Files {
                id,
                age,
                token,
                names,
                count,
                bytes,
            },
        }
    }

    /// What it takes in memory, where that is much.
    fn bytes(&self) -> usize {
        match &self.copy {
            Copied::Image { png, .. } => png.len(),
            _ => 0,
        }
    }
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
    /// Files copied here that devices may ask for.
    offers: Offers,
    listed: transfer::Listed,
    /// What is being got from devices, by token.
    fetches: HashMap<u64, transfer::Fetch>,
    /// Images that arrived, as one may be offered twice.
    taken: VecDeque<u64>,
    /// Images on their way here.
    arriving: HashSet<u64>,
    code: Option<Shown>,
    listening: Option<Listening>,
    opening: usize,
    /// Goes up with everything that gets a number: connections and texts.
    serial: u64,
    /// Devices just paired, until the connection that was made over is among the others.
    pairing: HashSet<String>,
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

/// The name of a file on another computer, to show: one line, as long as a name can be.
fn shown_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(255).collect()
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
        let offers = Offers::load(config.file.with_file_name("shared-files.json"));
        let link = Self(Arc::new(Inner {
            config,
            on_event: Box::new(on_event),
            state: Mutex::new(State {
                store,
                connections: Vec::new(),
                waiting: HashMap::new(),
                offers,
                listed: transfer::Listed::default(),
                fetches: HashMap::new(),
                taken: VecDeque::new(),
                arriving: HashSet::new(),
                code: None,
                listening: None,
                opening: 0,
                serial: 0,
                pairing: HashSet::new(),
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
        self.join_any(digits, found, port, stop)
    }

    fn join_any(
        &self,
        digits: &str,
        found: Vec<SocketAddr>,
        port: u16,
        stop: &AtomicBool,
    ) -> Result<Device, JoinError> {
        let mut problem = JoinError::NobodyThere;
        for at in found.into_iter().take(CODE_TRIES as usize) {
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
        if let Err(err) = channel.sender.send(&Message::Paired) {
            self.look_for(&device.id);
            return Err(err);
        }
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
        // Not one to call yet: it may not know this computer before it has heard from it,
        // and would have it forget.
        state.pairing.insert(device.id.clone());
        Ok(device)
    }

    /// From now on a device just paired is called when it is missing.
    fn look_for(&self, id: &str) {
        if self.state().pairing.remove(id) {
            self.wake();
        }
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
            state.pairing.remove(id);
            if let Err(err) = state.store.save() {
                log::error!("could not save the paired devices: {err:#}");
            }
            device
        };
        if self.state().store.devices.is_empty() {
            self.state().offers.clear();
        }
        log::info!("no longer paired with {}", device.name);
        self.listen_if_needed();
        self.tell(Event::Changed);
        Some(device)
    }

    // ---- copies ------------------------------------------------------------------------

    /// Send copied text to every paired device; one that is away gets it when it is back.
    pub fn send(&self, text: &str) {
        if text.chars().count() <= MAX_CHARS {
            self.send_copy(&Copied::Text(text.into()));
        }
    }

    /// Send a copied image, as PNG.
    pub fn send_image(&self, png: Vec<u8>) -> Result<()> {
        ensure!(png.len() <= MAX_IMAGE, "too large to send");
        self.send_copy(&Copied::Image {
            token: files::random()?,
            png: Arc::new(png),
        });
        Ok(())
    }

    /// Offer copied files: their names go now, they themselves when they are asked for.
    pub fn send_files(&self, paths: Vec<PathBuf>) -> Result<()> {
        ensure!(!paths.is_empty(), "no files");
        let about: Vec<_> = paths.iter().map(std::fs::metadata).collect();
        let count = paths.len();
        let name = |path: &PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned());
        let names = paths.iter().filter_map(name).take(NAMES).collect();
        let copy = Copied::Files {
            token: self.state().offers.add(paths)?,
            names,
            count,
            bytes: about
                .iter()
                .map(|about| about.as_ref().ok().filter(|a| a.is_file()).map(|a| a.len()))
                .sum(),
        };
        self.send_copy(&copy);
        Ok(())
    }

    fn send_copy(&self, copy: &Copied) {
        let mut away = false;
        {
            let state = &mut *self.state();
            for device in &state.store.devices {
                state.serial += 1;
                let copy = Waiting {
                    id: state.serial,
                    copy: copy.clone(),
                    copied: Instant::now(),
                };
                match state.connections.iter().rfind(|c| c.device == device.id) {
                    Some(connection) => {
                        let _ = connection.messages.send(copy.message());
                    }
                    None => away = true,
                }
                let waiting = state.waiting.entry(device.id.clone()).or_default();
                waiting.push_back(copy);
                if waiting.len() > WAITING {
                    waiting.pop_front();
                }
                while waiting.iter().map(Waiting::bytes).sum::<usize>() > WAITING_BYTES
                    && let Some(ix) = waiting.iter().position(|w| w.bytes() > 0)
                {
                    waiting.remove(ix);
                }
            }
        }
        if away {
            self.wake();
        }
    }

    /// Send a text for the app on a device, if it is connected: nothing is kept for later.
    pub fn send_note(&self, device: &str, text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_NOTE, "too large to send");
        // The parts stay together, as nothing else is sent while the state is held.
        let state = self.state();
        let Some(connection) = state.connections.iter().rfind(|c| c.device == device) else {
            return Ok(());
        };
        let mut rest = text;
        loop {
            let mut end = rest.len().min(NOTE_PART);
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            let (part, left) = rest.split_at(end);
            let _ = connection.messages.send(Message::Note {
                text: part.into(),
                last: left.is_empty(),
            });
            if left.is_empty() {
                return Ok(());
            }
            rest = left;
        }
    }

    /// The image with this token, while it waits for `device`.
    fn image(&self, device: &str, token: u64) -> Option<Arc<Vec<u8>>> {
        let state = self.state();
        state
            .waiting
            .get(device)?
            .iter()
            .find_map(|w| match &w.copy {
                Copied::Image { token: t, png } if *t == token => Some(png.clone()),
                _ => None,
            })
    }

    /// Send on the connection with this number; `false` when it has ended.
    fn answer(&self, serial: u64, message: Message) -> bool {
        let state = self.state();
        let connection = state.connections.iter().find(|c| c.serial == serial);
        connection.is_some_and(|c| c.messages.send(message).is_ok())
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
                for copy in waiting {
                    let _ = messages.send(copy.message());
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
        self.look_for(&device);
        let short = &device[..8.min(device.len())];
        log::info!("connected to {short}");
        let began = Instant::now();
        self.tell(Event::Changed);

        let (listening, ended) = mpsc::channel::<()>();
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
            sender.finish();
            let _ = ended.recv_timeout(GOODBYE);
            sender.close();
        });

        let (asks, to_answer) = mpsc::sync_channel(ASKS);
        std::thread::spawn({
            let (link, device) = (self.clone(), device.clone());
            move || transfer::serve(&link, &device, serial, &to_answer)
        });
        let ended = self.listen_to(&mut receiver, &device, ip, serial, &asks);
        drop(listening);
        log::info!("connection to {short} ended: {ended:#}");
        {
            let mut state = self.state();
            state.connections.retain(|c| c.serial != serial);
            state.fetches.retain(|_, fetch| !fetch.is_on(serial));
        }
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
        asks: &mpsc::SyncSender<Message>,
    ) -> anyhow::Error {
        if let Err(err) = receiver.set_timeout(SILENCE) {
            return err;
        }
        let mut note = String::new();
        let mut removed = false;
        loop {
            let message = match receiver.receive() {
                Ok(message) => message,
                Err(err) => return err,
            };
            // What it sent before it knew that it was removed here no longer counts.
            removed |= self.state().store.device(device).is_none();
            if removed {
                continue;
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
                    self.answer(serial, Message::Got { id });
                }
                Message::Image {
                    id,
                    age,
                    token,
                    bytes,
                } => {
                    let (taken, start) = {
                        let mut state = self.state();
                        let taken = state.taken.contains(&token) || bytes > MAX_IMAGE as u64;
                        // No device has more to offer than this.
                        let start = !taken
                            && state.arriving.len() < WAITING
                            && state.arriving.insert(token);
                        (taken, start)
                    };
                    if taken {
                        self.answer(serial, Message::Got { id });
                    } else if start {
                        let (link, device) = (self.clone(), device.to_string());
                        std::thread::spawn(move || {
                            link.take_image(&device, id, age, token, bytes);
                            link.state().arriving.remove(&token);
                        });
                    }
                }
                Message::Files {
                    id,
                    age,
                    token,
                    names,
                    count,
                    bytes,
                } => {
                    self.tell(Event::Files {
                        device: device.into(),
                        token,
                        names: names
                            .iter()
                            .take(NAMES)
                            .map(|name| shown_name(name))
                            .collect(),
                        count,
                        bytes,
                        age,
                    });
                    self.answer(serial, Message::Got { id });
                }
                ask @ (Message::List { .. } | Message::Ask { .. }) => {
                    // Nobody asks for more at once.
                    if asks.try_send(ask).is_err() {
                        return anyhow!("it asked for too much at once");
                    }
                }
                Message::Listing { token, .. }
                | Message::Piece { token, .. }
                | Message::Gone { token, .. } => self.answered(serial, token, message),
                Message::Note { text, last } => {
                    if note.len() + text.len() > MAX_NOTE {
                        return anyhow!("it sent too long a note");
                    }
                    note.push_str(&text);
                    if last {
                        self.tell(Event::Note {
                            device: device.into(),
                            text: std::mem::take(&mut note),
                        });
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
                let is_here = |d: &Device| {
                    state.pairing.contains(&d.id)
                        || state.connections.iter().any(|c| c.device == d.id)
                };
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

    /// The connection they paired over is the only one: nobody calls the other meanwhile,
    /// who may not know the caller yet and would have it forget.
    #[test]
    fn pairing_makes_one_connection() {
        let pairs: Vec<_> = (0..24).map(|_| std::thread::spawn(paired)).collect();
        for pair in pairs {
            let (a, b) = pair.join().unwrap();
            std::thread::sleep(Duration::from_millis(20));
            for side in [&a, &b] {
                assert_eq!(side.link.devices().len(), 1);
                // The number of a connection is that of the last thing sent or opened.
                assert_eq!(side.link.state().serial, 1);
            }
        }
    }

    #[test]
    fn notes_arrive_whole_and_in_order() {
        let (a, b) = paired();
        let device = a.link.devices()[0].0.id.clone();
        let long = "\u{1}\u{1F600}x".repeat(200_000);
        for text in ["", "short", &long, "after"] {
            a.link.send_note(&device, text).unwrap();
        }
        a.link.send_note("nobody", "x").unwrap();
        for text in ["", "short", &long, "after"] {
            let got = b.wait("note", |event| match event {
                Event::Note { text, .. } => Some(text),
                _ => None,
            });
            assert!(got == text);
        }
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
    fn an_image_arrives_whole() {
        let (a, b) = paired();
        let png: Vec<u8> = (0..channel::PIECE * 10 + 7)
            .map(|i| (i * 7 % 251) as u8)
            .collect();
        a.link.send_image(png.clone()).unwrap();
        a.link.send("a text after it");
        let got = b.wait("image", |event| match event {
            Event::Image { png, .. } => Some(png),
            _ => None,
        });
        assert!(got == png);
        a.until("taken", |link| {
            link.state().waiting.values().all(VecDeque::is_empty)
        });
        assert!(b.link.state().fetches.is_empty());
        assert!(a.link.send_image(vec![0; MAX_IMAGE + 1]).is_err());
    }

    /// Files copied on `a`, as `b` hears of them: the device, the token and the names.
    fn offered(a: &Side, b: &Side, paths: Vec<PathBuf>) -> (String, u64, Vec<String>) {
        a.link.send_files(paths).unwrap();
        b.wait("files", |event| match event {
            Event::Files {
                device,
                token,
                names,
                ..
            } => Some((device, token, names)),
            _ => None,
        })
    }

    #[test]
    fn files_and_folders_come_when_they_are_asked_for() {
        let (a, b) = paired();
        let from = tempfile::tempdir().unwrap();
        let folder = from.path().join("project");
        std::fs::create_dir_all(folder.join("src/empty")).unwrap();
        let big: Vec<u8> = (0..channel::PIECE * 20 + 3)
            .map(|i| (i % 253) as u8)
            .collect();
        std::fs::write(folder.join("src/big.bin"), &big).unwrap();
        for i in 0..200 {
            std::fs::write(folder.join(format!("{i}.txt")), format!("file {i}")).unwrap();
        }
        let note = from.path().join("ملاحظة.txt");
        std::fs::write(&note, "").unwrap();

        let (device, token, names) = offered(&a, &b, vec![folder, note]);
        assert_eq!(names, ["project", "ملاحظة.txt"]);
        let into = b.dir.path().join("got");
        let seen = Mutex::new((0, 0));
        let go = AtomicBool::new(false);
        let got = b
            .link
            .fetch(&device, token, &into, &[], &go, |done, total| {
                *seen.lock().unwrap() = (done, total);
            })
            .unwrap();
        assert_eq!(got, [into.join("project"), into.join("ملاحظة.txt")]);
        assert!(std::fs::read(into.join("project/src/big.bin")).unwrap() == big);
        assert!(into.join("project/src/empty").is_dir());
        assert_eq!(std::fs::read(&got[1]).unwrap(), b"");
        for i in 0..200 {
            let text = std::fs::read_to_string(into.join(format!("project/{i}.txt"))).unwrap();
            assert_eq!(text, format!("file {i}"));
        }
        let (done, total) = *seen.lock().unwrap();
        assert!(done == total && total > big.len() as u64);
    }

    #[test]
    fn what_is_here_already_is_not_sent_again() {
        let (a, b) = paired();
        let from = tempfile::tempdir().unwrap();
        let folder = from.path().join("project");
        std::fs::create_dir_all(folder.join("empty")).unwrap();
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        let note = from.path().join("note.txt");
        std::fs::write(&note, "a note").unwrap();
        let paths = vec![folder.clone(), note.clone()];
        let (device, token, _) = offered(&a, &b, paths.clone());
        let go = AtomicBool::new(false);
        let mut folders: Vec<PathBuf> = Vec::new();
        // Whether it came over, rather than being used again.
        let mut comes = || {
            let into = b.dir.path().join(format!("got {}", folders.len()));
            let got = b
                .link
                .fetch(&device, token, &into, &folders, &go, |_, _| {})
                .unwrap();
            let new = got[0].starts_with(&into);
            assert_eq!(new, into.exists());
            assert_eq!(
                std::fs::read(&got[1]).unwrap(),
                std::fs::read(&note).unwrap()
            );
            if new {
                folders.push(into);
            }
            (new, got)
        };
        assert!(comes().0);
        let (new, got) = comes();
        assert!(!new);
        // Changed there: copied again, the same files keep their number.
        std::fs::write(&note, "a longer note").unwrap();
        a.link.send_files(paths).unwrap();
        assert!(comes().0);
        assert!(!comes().0);
        std::fs::write(folder.join("b.txt"), "two").unwrap();
        assert!(comes().0);
        std::fs::remove_file(folder.join("a.txt")).unwrap();
        let (new, latest) = comes();
        assert!(new && latest[0] != got[0]);
        // Changed here.
        std::fs::write(latest[0].join("mine.txt"), "").unwrap();
        assert!(comes().0);
        assert!(!comes().0);
    }

    #[test]
    fn only_what_was_offered_can_be_had() {
        let (a, b) = paired();
        let from = tempfile::tempdir().unwrap();
        let file = from.path().join("a.txt");
        std::fs::write(&file, "secret").unwrap();
        let (device, token, _) = offered(&a, &b, vec![file.clone()]);
        let into = b.dir.path().join("got");
        let go = AtomicBool::new(false);
        let fetch = |token| b.link.fetch(&device, token, &into, &[], &go, |_, _| {});
        assert!(fetch(token ^ 1).is_err());
        assert!(!into.exists());
        // Deleted since.
        std::fs::remove_file(&file).unwrap();
        let err = fetch(token).unwrap_err().to_string();
        assert!(err.contains("a.txt is no longer there"), "{err}");
        // Stopped by the user.
        std::fs::write(&file, "secret").unwrap();
        go.store(true, Ordering::Relaxed);
        assert!(fetch(token).unwrap_err().is::<Stopped>());
        assert!(!into.exists() && b.link.state().fetches.is_empty());
    }

    #[test]
    fn a_stopped_fetch_can_be_started_again_at_once() {
        let (a, b) = paired();
        let from = tempfile::tempdir().unwrap();
        let file = from.path().join("big.bin");
        let big: Vec<u8> = (0..channel::PIECE * 30).map(|i| (i % 247) as u8).collect();
        std::fs::write(&file, &big).unwrap();
        let (device, token, _) = offered(&a, &b, vec![file]);
        for i in 0..5 {
            let into = b.dir.path().join(format!("got {i}"));
            let stop = AtomicBool::new(false);
            let stopped = b.link.fetch(&device, token, &into, &[], &stop, |done, _| {
                stop.store(done as usize >= channel::PIECE * i, Ordering::Relaxed);
            });
            assert!(stopped.unwrap_err().is::<Stopped>());
            let go = AtomicBool::new(false);
            let got = b.link.fetch(&device, token, &into, &[], &go, |_, _| {});
            assert!(std::fs::read(&got.unwrap()[0]).unwrap() == big);
        }
    }

    #[test]
    fn a_fetch_goes_on_after_the_connection_breaks() {
        let (a, b) = paired();
        let from = tempfile::tempdir().unwrap();
        let file = from.path().join("big.bin");
        let big: Vec<u8> = (0..channel::PIECE * 40).map(|i| (i % 249) as u8).collect();
        std::fs::write(&file, &big).unwrap();
        let (device, token, _) = offered(&a, &b, vec![file]);
        let into = b.dir.path().join("got");
        let broken = AtomicBool::new(false);
        let got = b
            .link
            .fetch(
                &device,
                token,
                &into,
                &[],
                &AtomicBool::new(false),
                |done, _| {
                    if done as usize > big.len() / 3 && !broken.swap(true, Ordering::Relaxed) {
                        b.link.state().connections.clear();
                    }
                },
            )
            .unwrap();
        assert!(broken.load(Ordering::Relaxed));
        assert!(std::fs::read(&got[0]).unwrap() == big);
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
    fn not_everyone_who_answers_gets_a_guess_at_a_typed_code() {
        // Someone on the network who answers from many ports, with another guess on each.
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut found = Vec::new();
        for _ in 0..CODE_TRIES * 2 {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            found.push(listener.local_addr().unwrap());
            let calls = calls.clone();
            std::thread::spawn(move || {
                let (key, _) = channel::tests::keypair();
                let mut channel = channel::accept(listener.accept().unwrap().0, &key).unwrap();
                calls.fetch_add(1, Ordering::Relaxed);
                let about = About {
                    name: "guess".into(),
                    os: "linux".into(),
                    port: 1,
                };
                let _ = pair::shown(&mut channel, "000000", &about);
            });
        }
        let a = side("a");
        let joined = a.link.join_any("482913", found, 1, &AtomicBool::new(false));
        assert!(matches!(joined, Err(JoinError::WrongCode)));
        assert_eq!(calls.load(Ordering::Relaxed), CODE_TRIES);
    }

    #[test]
    fn names_from_other_computers_are_one_line() {
        assert_eq!(shown_name("a\nb\u{1b}[2J.txt"), "ab[2J.txt");
        assert_eq!(shown_name(&"x".repeat(5000)).len(), 255);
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
    fn a_device_that_is_sending_finds_out_that_it_was_removed() {
        let (a, b) = paired();
        let key = b.link.state().store.private;
        let port = a.link.state().listening.as_ref().unwrap().port;
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut device = channel::connect(stream, &key, Purpose::Talk, None).unwrap();
        let connections = |link: &Link| link.state().connections.len();
        a.until("a second connection", |link| connections(link) == 2);

        let id = a.link.devices()[0].0.id.clone();
        a.link.remove(&id);
        // It is busy, and reads only then.
        for _ in 0..20 {
            device.sender.send(&Message::Ping).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        while !matches!(device.receiver.receive().unwrap(), Message::Forget) {}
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
