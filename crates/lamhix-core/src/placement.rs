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
}
