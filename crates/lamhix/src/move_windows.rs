use std::sync::Mutex;
use std::time::Duration;

use gpui::{App, Global, Task};
use lamhix_core::gesture::{Gesture, Held};
use lamhix_core::placement::{self, Area, Memory, Now, Order, Placement, Rect, Step};
use lamhix_core::workspaces::Display;

#[cfg(all(unix, not(target_os = "macos")))]
use crate::linux_windows as system;
#[cfg(target_os = "macos")]
use crate::mac_windows as system;
#[cfg(target_os = "windows")]
use crate::win_place as system;
use crate::{config, native, place_shadow};

static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

fn with_memory<T>(f: impl FnOnce(&mut Memory) -> T) -> T {
    let mut memory = MEMORY.lock().unwrap_or_else(|err| err.into_inner());
    f(memory.get_or_insert_default())
}

pub fn order(placement: Placement, again: bool, cx: &App) -> Order {
    let settings = config::get(cx);
    Order {
        gaps: settings.gaps(),
        cycles: again && settings.cycle_sizes.unwrap_or(true),
        ..Order::new(placement)
    }
}

pub fn run(order: Order) {
    let place = move || {
        if let Err(err) = system::carry_out(&order) {
            log::warn!("could not move the window: {err:#}");
            native::notify("The window stayed where it is".into(), format!("{err:#}"));
        }
    };
    #[cfg(not(target_os = "macos"))]
    std::thread::spawn(place);
    #[cfg(target_os = "macos")]
    place();
}

pub fn place_in_front(cx: &App) -> Task<Option<Area>> {
    let look = || {
        let (now, displays) = system::in_front()?;
        let (whole, work) = parts(&displays);
        Area::of(now.seen, work[placement::display_of(now.seen, &whole)?])
    };
    #[cfg(not(target_os = "macos"))]
    return cx.background_executor().spawn(async move { look() });
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        Task::ready(look())
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn moves(order: &Order) -> bool {
    use Placement::*;
    match order.placement {
        Maximize => order.gaps.screen > 0,
        Minimize | FullScreen | NextDesktop | PreviousDesktop => false,
        _ => true,
    }
}

fn parts(displays: &[Display]) -> (Vec<Rect>, Vec<Rect>) {
    let displays = displays.iter();
    displays
        .map(|display| (display.whole, display.work))
        .unzip()
}

pub fn decide(order: &Order, now: &Now, displays: &[Display]) -> anyhow::Result<Step> {
    let (whole, work) = parts(displays);
    let step = with_memory(|memory| memory.decide(order, now, &whole, &work));
    if matches!(step, Ok(Step::Put { .. })) && order.back.is_none() {
        crate::undo::moved(now.window, now.frame, now.maximized, order.placement);
    }
    step.map_err(anyhow::Error::msg)
}

pub fn kept_on(is: Rect, to: Rect, displays: &[Display]) -> Rect {
    let (whole, works) = parts(displays);
    match placement::display_of(to, &whole) {
        Some(on) => placement::kept_on(is, to, works[on]),
        None => is,
    }
}

pub fn came_to(window: u64, frame: Rect) {
    with_memory(|memory| memory.came_to(window, frame));
}

pub struct Look {
    pub held: Held,
    pub at: (i32, i32),
    pub busy: bool,
}

#[derive(Debug, Clone, Copy)]
enum Move {
    Start((i32, i32)),
    To((i32, i32)),
    End(bool),
}

static WATCHED: Mutex<Option<(Held, async_channel::Sender<Move>)>> = Mutex::new(None);

pub fn follow(mut look: impl FnMut() -> Look) {
    let watched = WATCHED
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    let Some((keys, tell)) = watched else { return };
    let first = look();
    if first.held != keys {
        return;
    }
    let let_go = |look: &mut dyn FnMut() -> Look| {
        while look().held == keys {
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    if first.busy {
        return let_go(&mut look);
    }
    let mut at = first.at;
    let _ = tell.try_send(Move::Start(at));
    loop {
        std::thread::sleep(Duration::from_millis(8));
        let now = look();
        if now.busy || now.held != keys {
            let more = |held: fn(&Held) -> bool| held(&now.held) && !held(&keys);
            let another = more(|it| it.ctrl)
                || more(|it| it.alt)
                || more(|it| it.shift)
                || more(|it| it.command);
            let _ = tell.try_send(Move::End(!now.busy && !another));
            return let_go(&mut look);
        }
        if now.at != at {
            at = now.at;
            let _ = tell.try_send(Move::To(at));
        }
    }
}

pub fn mouse_works() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    return !native::on_wayland();
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    true
}

pub fn not_allowed() -> Option<String> {
    let allowed = crate::permissions::is_allowed(crate::permissions::Permission::Control);
    (!allowed).then(native::how_to_allow)
}

struct Mouse {
    keys: Option<Held>,
    _moves: Task<()>,
}
impl Global for Mouse {}

struct Going {
    gesture: Gesture,
    start: (i32, i32),
    window: Option<Option<(Now, Vec<Display>)>>,
    order: Option<Order>,
}

pub fn init(cx: &mut App) {
    let (tell, told) = async_channel::unbounded();
    let moves = cx.spawn(async move |cx| {
        let mut going = None;
        while let Ok(mut next) = told.recv().await {
            while let Move::To(_) = next
                && let Ok(newer) = told.try_recv()
            {
                next = newer;
            }
            cx.update(|cx| on_move(next, &mut going, cx));
        }
    });
    cx.set_global(Mouse {
        keys: None,
        _moves: moves,
    });
    *WATCHED.lock().unwrap_or_else(|err| err.into_inner()) = Some((Held::default(), tell));
    apply(cx);
    #[cfg(all(unix, not(target_os = "macos")))]
    if native::on_wayland() {
        std::thread::spawn(crate::linux_windows::gnome::renew);
    }
}

pub fn apply(cx: &mut App) {
    if !cx.has_global::<Mouse>() {
        return;
    }
    let keys = Held::parse(&config::get(cx).mouse_keys).filter(|_| mouse_works());
    let mouse = cx.global_mut::<Mouse>();
    if mouse.keys == keys {
        return;
    }
    mouse.keys = keys;
    if let Some((held, _)) = &mut *WATCHED.lock().unwrap_or_else(|err| err.into_inner()) {
        *held = keys.unwrap_or_default();
    }
    match keys {
        Some(_) => {
            system::watch();
            log::info!("windows go with the mouse");
        }
        None => {
            system::stop();
            log::info!("windows don't go with the mouse");
        }
    }
}

fn on_move(next: Move, going: &mut Option<Going>, cx: &mut App) {
    match next {
        Move::Start(at) => {
            *going = Some(Going {
                gesture: Gesture::new(at, native::display_scale(at)),
                start: at,
                window: None,
                order: None,
            });
        }
        Move::To(at) => {
            let Some(going) = going else { return };
            let displays = match &going.window {
                Some(Some((_, displays))) => displays.clone(),
                Some(None) => return,
                None => system::displays(),
            };
            let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
            let placement = going.gesture.at(at, &whole);
            going.order = None;
            let Some(placement) = placement else {
                place_shadow::hide(cx);
                return;
            };
            let window = going.window.get_or_insert_with(|| {
                #[cfg(target_os = "windows")]
                system::keep_menus_closed();
                let window = system::under(going.start);
                if window.is_none() {
                    log::info!("no window under the mouse");
                }
                window
            });
            let Some((now, displays)) = window else {
                return;
            };
            let order = Order {
                window: Some(now.window),
                on: Some(at),
                ..order(placement, false, cx)
            };
            let (whole, work) = parts(displays);
            let place = with_memory(|memory| memory.preview(&order, now, &whole, &work));
            let display = placement::display_of(Rect::new(at.0, at.1, 1, 1), &whole);
            match place.zip(display) {
                Some((place, display)) => {
                    place_shadow::show(place, whole[display], placement::title(placement), cx);
                    going.order = Some(order);
                }
                None => place_shadow::hide(cx),
            }
        }
        Move::End(done) => {
            place_shadow::hide(cx);
            let order = going.take().and_then(|going| going.order);
            if let Some(order) = order.filter(|_| done) {
                log::info!("with the mouse: {}", placement::title(order.placement));
                run(order);
            }
        }
    }
}
