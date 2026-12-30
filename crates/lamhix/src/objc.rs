use std::ffi::{CStr, CString, c_char, c_void};

pub type Id = *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> Id;
    fn objc_autoreleasePoolPop(pool: Id);
}

pub struct Pool(Id);

impl Pool {
    pub fn new() -> Self {
        // SAFETY: popped on drop, and pools are kept on the stack, so in order.
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        // SAFETY: pushed in `new`.
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

pub fn class(name: &CStr) -> Id {
    // SAFETY: a lookup by a C string.
    unsafe { objc_getClass(name.as_ptr()) }
}

pub unsafe fn send(to: Id, name: &CStr, with: usize) -> Id {
    // SAFETY: up to the caller.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(to, sel_registerName(name.as_ptr()), with)
    }
}

pub unsafe fn send2(to: Id, name: &CStr, a: usize, b: usize) -> Id {
    // SAFETY: up to the caller.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id, usize, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(to, sel_registerName(name.as_ptr()), a, b)
    }
}

pub unsafe fn send3(to: Id, name: &CStr, a: usize, b: usize, c: usize) -> Id {
    // SAFETY: up to the caller.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id, usize, usize, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(to, sel_registerName(name.as_ptr()), a, b, c)
    }
}

#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub unsafe fn set_frame(window: Id, [x, y, width, height]: [f64; 4]) {
    let frame = Rect {
        x,
        y,
        width,
        height,
    };
    // SAFETY: up to the caller.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id, Rect, bool) =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(
            window,
            sel_registerName(c"setFrame:display:".as_ptr()),
            frame,
            true,
        )
    }
}

pub unsafe fn send_rect(to: Id, name: &CStr) -> [f64; 4] {
    #[cfg(target_arch = "x86_64")]
    let entry = objc_msgSend_stret as *const c_void;
    #[cfg(not(target_arch = "x86_64"))]
    let entry = objc_msgSend as *const c_void;
    // SAFETY: up to the caller.
    let rect = unsafe {
        let send: unsafe extern "C" fn(Id, Id) -> Rect = std::mem::transmute(entry);
        send(to, sel_registerName(name.as_ptr()))
    };
    [rect.x, rect.y, rect.width, rect.height]
}

pub unsafe fn responds(to: Id, method: &CStr) -> bool {
    // SAFETY: every object has respondsToSelector:, which returns a BOOL.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id, Id) -> bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(
            to,
            sel_registerName(c"respondsToSelector:".as_ptr()),
            sel_registerName(method.as_ptr()),
        )
    }
}

pub fn string(text: &str) -> Id {
    let text = CString::new(text).unwrap_or_default();
    // SAFETY: NSString copies the bytes.
    unsafe {
        send(
            class(c"NSString"),
            c"stringWithUTF8String:",
            text.as_ptr() as usize,
        )
    }
}

pub unsafe fn text(string: Id) -> String {
    // SAFETY: the bytes live as long as the string.
    unsafe {
        if !responds(string, c"UTF8String") {
            return String::new();
        }
        let bytes = send(string, c"UTF8String", 0) as *const c_char;
        if bytes.is_null() {
            return String::new();
        }
        CStr::from_ptr(bytes).to_string_lossy().into_owned()
    }
}

pub unsafe fn items(array: Id) -> Vec<Id> {
    // SAFETY: only arrays (and ordered sets) have objectAtIndex: and count.
    unsafe {
        if !responds(array, c"objectAtIndex:") {
            return Vec::new();
        }
        let count = send(array, c"count", 0) as usize;
        (0..count)
            .map(|i| send(array, c"objectAtIndex:", i))
            .collect()
    }
}
