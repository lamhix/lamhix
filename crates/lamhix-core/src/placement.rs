//! Window layouts: where "Left Half", "Center Third"… put a window inside a screen's work
//! area. Pure geometry; the app moves the window.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placement {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    RightTwoThirds,
    Maximize,
    AlmostMaximize,
    Center,
    NextDisplay,
}

/// Screen pixels: position and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Where a window at `current` goes in `work` (the screen minus taskbar or dock).
/// [`Placement::NextDisplay`] keeps the position relative to `work` (pass the next
/// screen's work area and the window's spot relative to its old one).
pub fn place(placement: Placement, work: Rect, current: Rect) -> Rect {
    use Placement::*;
    let Rect {
        x,
        y,
        width: w,
        height: h,
    } = work;
    let column = |from: i32, to: i32| Rect::new(x + w * from / 3, y, w * to / 3 - w * from / 3, h);
    match placement {
        LeftHalf => Rect::new(x, y, w / 2, h),
        RightHalf => Rect::new(x + w / 2, y, w - w / 2, h),
        TopHalf => Rect::new(x, y, w, h / 2),
        BottomHalf => Rect::new(x, y + h / 2, w, h - h / 2),
        LeftThird => column(0, 1),
        CenterThird => column(1, 2),
        RightThird => column(2, 3),
        LeftTwoThirds => column(0, 2),
        RightTwoThirds => column(1, 3),
        Maximize => work,
        AlmostMaximize => {
            let (nw, nh) = (w * 9 / 10, h * 9 / 10);
            Rect::new(x + (w - nw) / 2, y + (h - nh) / 2, nw, nh)
        }
        Center | NextDisplay => {
            let (nw, nh) = (current.width.min(w), current.height.min(h));
            Rect::new(x + (w - nw) / 2, y + (h - nh) / 2, nw, nh)
        }
    }
}

/// Which of `displays` a window is on: the one with most of it, or the nearest where it is
/// on none.
pub fn display_of(window: Rect, displays: &[Rect]) -> Option<usize> {
    // How far two ranges overlap; below zero, how far apart they are.
    let shared = |a: i32, a_len: i32, b: i32, b_len: i32| -> i64 {
        i64::from((a + a_len).min(b + b_len)) - i64::from(a.max(b))
    };
    let fit = |display: &Rect| {
        let across = shared(window.x, window.width, display.x, display.width);
        let down = shared(window.y, window.height, display.y, display.height);
        if across > 0 && down > 0 {
            across * down
        } else {
            across.min(0) + down.min(0)
        }
    };
    (0..displays.len()).max_by_key(|i| fit(&displays[*i]))
}

/// Where the launcher's top edge rests, in logical pixels: on the screen's middle line,
/// so the search field sits where the eye already is and the results open
/// downwards. Pulled up only as far as needed to keep `margin` between the window and the
/// dock or taskbar (the bottom of `visible`, the screen minus those), and never above the
/// top of `visible` (the menu bar).
pub fn launcher_top(
    screen_top: f32,
    screen_height: f32,
    visible_top: f32,
    visible_height: f32,
    window_height: f32,
    margin: f32,
) -> f32 {
    let middle = screen_top + screen_height / 2.;
    let lowest = visible_top + visible_height - window_height - margin;
    middle.min(lowest).max(visible_top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Placement::*;

    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    const WINDOW: Rect = Rect {
        x: 100,
        y: 100,
        width: 800,
        height: 600,
    };

    #[test]
    fn halves_and_thirds_tile_the_work_area() {
        assert_eq!(place(LeftHalf, WORK, WINDOW), Rect::new(0, 0, 960, 1040));
        assert_eq!(place(RightHalf, WORK, WINDOW), Rect::new(960, 0, 960, 1040));
        assert_eq!(
            place(BottomHalf, WORK, WINDOW),
            Rect::new(0, 520, 1920, 520)
        );
        assert_eq!(
            place(CenterThird, WORK, WINDOW),
            Rect::new(640, 0, 640, 1040)
        );
        assert_eq!(
            place(RightTwoThirds, WORK, WINDOW),
            Rect::new(640, 0, 1280, 1040)
        );
    }

    #[test]
    fn odd_sizes_leave_no_gap() {
        let work = Rect::new(-1280, 30, 1281, 1001);
        let left = place(LeftHalf, work, WINDOW);
        let right = place(RightHalf, work, WINDOW);
        assert_eq!(left.x + left.width, right.x);
        assert_eq!(right.x + right.width, work.x + work.width);
        let thirds = [LeftThird, CenterThird, RightThird].map(|p| place(p, work, WINDOW));
        assert_eq!(thirds[0].x + thirds[0].width, thirds[1].x);
        assert_eq!(thirds[2].x + thirds[2].width, work.x + work.width);
    }

    #[test]
    fn center_keeps_the_size_and_fits_it() {
        assert_eq!(place(Center, WORK, WINDOW), Rect::new(560, 220, 800, 600));
        let huge = Rect::new(0, 0, 4000, 3000);
        assert_eq!(place(Center, WORK, huge), WORK);
        assert_eq!(
            place(AlmostMaximize, WORK, WINDOW),
            Rect::new(96, 52, 1728, 936)
        );
    }

    #[test]
    fn a_window_is_on_the_display_with_most_of_it() {
        let displays = [
            Rect::new(-1280, 0, 1280, 800),
            Rect::new(0, 0, 1920, 1080),
            Rect::new(1920, 0, 1000, 1000),
        ];
        assert_eq!(display_of(WINDOW, &displays), Some(1));
        let across = Rect::new(-600, 100, 1000, 600);
        assert_eq!(display_of(across, &displays), Some(0));
        let lost = Rect::new(5000, 100, 300, 300);
        assert_eq!(display_of(lost, &displays), Some(2));
        assert_eq!(display_of(WINDOW, &[]), None);
    }

    #[test]
    fn launcher_top_sits_on_the_middle_line() {
        // Windows, 1920 x 1080 with a 48 px taskbar.
        assert_eq!(launcher_top(0., 1080., 0., 1032., 468., 8.), 540.);
        // macOS, 1920 x 1080 with a 25 px menu bar and a 70 px dock: 6 px short of the
        // middle, so the window stays clear of the dock.
        assert_eq!(launcher_top(0., 1080., 25., 985., 468., 8.), 534.);
    }

    #[test]
    fn launcher_top_keeps_clear_of_the_dock() {
        // A 14-inch MacBook: 982 points high, menu bar 38, dock 75. The middle (491) would
        // put the bottom under the dock, so it moves up just enough.
        assert_eq!(launcher_top(0., 982., 38., 869., 468., 8.), 431.);
    }

    #[test]
    fn launcher_top_never_goes_above_the_menu_bar() {
        assert_eq!(launcher_top(0., 600., 25., 520., 468., 8.), 69.);
        assert_eq!(launcher_top(0., 500., 25., 420., 468., 8.), 25.);
    }

    #[test]
    fn launcher_top_follows_a_screen_that_does_not_start_at_zero() {
        // A second screen above the main one.
        assert_eq!(launcher_top(-1080., 1080., -1080., 1080., 468., 8.), -540.);
    }
}
