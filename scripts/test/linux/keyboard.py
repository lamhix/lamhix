"""A keyboard for a Wayland desktop that has none. wtype brings one for a moment and takes
it away again, which no real one does, so this one stays: `keyboard.py serve` plugs it in,
and `keyboard.py -M ctrl k -m ctrl` presses keys on it with the arguments of wtype. sway and
Hyprland take it as a virtual keyboard, KDE as its own "fake input", GNOME as that of a
remote desktop."""

import array
import os
import socket
import struct
import sys
import time

RUNTIME = os.environ["XDG_RUNTIME_DIR"]
SOCKET = f"{RUNTIME}/keyboard"
# Their names, their X11 numbers, and those on a real keyboard.
NAMED = {
    "Return": (0xFF0D, 28), "Down": (0xFF54, 108), "Up": (0xFF52, 103), "Right": (0xFF53, 106), "Left": (0xFF51, 105),
    "Tab": (0xFF09, 15), "Escape": (0xFF1B, 1), "Delete": (0xFFFF, 111), "BackSpace": (0xFF08, 14), "ctrl": (0xFFE3, 29),
    "shift": (0xFFE1, 42), "alt": (0xFFE9, 56), "logo": (0xFFEB, 125), "F7": (0xFFC4, 65), "F8": (0xFFC5, 66), "F9": (0xFFC6, 67),
    "F10": (0xFFC7, 68), "F11": (0xFFC8, 87),
}
# The rows of a US keyboard, by the number of their first key.
ROWS = {2: "1234567890-=", 16: "qwertyuiop[]", 30: "asdfghjkl;'`", 43: "\\zxcvbnm,./", 57: " "}
ROWS = {c: first + at for first, row in ROWS.items() for at, c in enumerate(row)}
# What Shift makes of them: typed with it, for desktops drop keys that no keyboard has.
SHIFTED = dict(zip('~!@#$%^&*()_+{}|:"<>?', "`1234567890-=[]\\;',./"))
SHIFTED.update((c.upper(), c) for c in ROWS if c.isalpha())
# As X11 counts the modifiers that are held.
HELD = {"shift": ("Shift", 1), "ctrl": ("Control", 4), "alt": ("Mod1", 8), "logo": ("Mod4", 64)}
LETTERS = [chr(c) for c in (*range(0x20, 0x7F), *range(0x621, 0x63B), *range(0x641, 0x64B), *range(0x660, 0x66A))]


class Wayland:
    """As much of the protocol as a keyboard needs: requests out, the list of globals in."""

    def __init__(self):
        self.wire = socket.socket(socket.AF_UNIX)
        self.wire.connect(os.path.join(RUNTIME, os.environ["WAYLAND_DISPLAY"]))
        self.last = 1
        self.globals = {}
        registry, done = self.new(), self.new()
        self.send(1, 1, "u", registry)
        self.send(1, 0, "u", done)
        self.registry = registry
        rest = b""
        while True:
            rest += self.wire.recv(65536)
            while len(rest) >= 8:
                target, head = struct.unpack("=II", rest[:8])
                if len(rest) < head >> 16:
                    break
                body, rest = rest[8 : head >> 16], rest[head >> 16 :]
                if target == registry and head & 0xFFFF == 0:
                    number, size = struct.unpack("=II", body[:8])
                    name = body[8 : 8 + size - 1].decode()
                    self.globals[name] = (number, struct.unpack("=I", body[-4:])[0])
                elif target == done:
                    return

    def new(self):
        self.last += 1
        return self.last

    def send(self, target, request, kinds="", *values, fd=None):
        body = b""
        for kind, value in zip(kinds, values):
            if kind == "s":
                text = value.encode() + b"\0"
                body += struct.pack("=I", len(text)) + text + b"\0" * (-len(text) % 4)
            else:
                body += struct.pack("=I", value)
        message = struct.pack("=II", target, (8 + len(body)) << 16 | request) + body
        ancillary = [] if fd is None else [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [fd]))]
        self.wire.sendmsg([message], ancillary)

    def bind(self, name, most):
        number, version = self.globals[name]
        mine = self.new()
        version = min(version, most)
        self.send(self.registry, 0, "usuu", number, name, version, mine)
        return mine, version

    def alive(self):
        """Reads what the desktop says, for it to have room for more."""
        self.wire.setblocking(False)
        try:
            return self.wire.recv(65536) != b""
        except BlockingIOError:
            return True
        finally:
            self.wire.setblocking(True)


class Virtual:
    def __init__(self, wayland):
        self.wayland = wayland
        seat, _ = wayland.bind("wl_seat", 1)
        manager, _ = wayland.bind("zwp_virtual_keyboard_manager_v1", 1)
        self.me = wayland.new()
        wayland.send(manager, 0, "uu", seat, self.me)
        symbols = {**{name: f"0x{sym:x}" for name, (sym, _) in NAMED.items()}, **{c: f"U{ord(c):04X}" for c in LETTERS if c not in SHIFTED}}
        # Hotkeys go by the place of a key, so those of a real keyboard are where they are on
        # one, and the others where it has none.
        places = {**{name: code for name, (_, code) in NAMED.items()}, **ROWS}
        spare = iter(sorted(set(range(1, 248)) - set(places.values()), reverse=True))
        self.codes = {name: places.get(name) or next(spare) for name in symbols}
        self.held = 0
        codes = "".join(f"<K{at}> = {at + 8};" for at in self.codes.values())
        above = {low: f", U{ord(high):04X}" for high, low in SHIFTED.items()}
        keys = "".join(f"key <K{self.codes[name]}> {{[{symbol}{above.get(name, '')}]}};" for name, symbol in symbols.items())
        held = "".join(f"modifier_map {name} {{ <K{self.codes[key]}> }}; " for key, (name, _) in HELD.items())
        text = (
            f'xkb_keymap {{ xkb_keycodes "k" {{ minimum = 8; maximum = 255; {codes} }}; '
            'xkb_types "k" { include "complete" }; xkb_compatibility "k" { include "complete" }; '
            f'xkb_symbols "k" {{ {keys} {held}}}; }};\0'
        ).encode()
        fd = os.memfd_create("keymap")
        os.write(fd, text)
        wayland.send(self.me, 0, "uu", 1, len(text), fd=fd)

    def key(self, name, down):
        if name in SHIFTED:
            for each in ("shift", SHIFTED[name])[:: 1 if down else -1]:
                self.key(each, down)
            return
        self.wayland.send(self.me, 1, "uuu", int(time.monotonic() * 1000) & 0xFFFFFFFF, self.codes[name], down)
        if name in HELD:
            self.held ^= HELD[name][1]
            self.wayland.send(self.me, 2, "uuuu", self.held, 0, 0, 0)


class Kde:
    def __init__(self, wayland):
        self.wayland = wayland
        self.me, self.version = wayland.bind("org_kde_kwin_fake_input", 6)
        wayland.send(self.me, 0, "ss", "checks", "the keyboard of a test")
        self.codes = ROWS

    def key(self, name, down):
        if name in NAMED:
            self.wayland.send(self.me, 10, "uu", NAMED[name][1], down)
        elif name.isupper() and name.lower() in self.codes:
            for code in (42, self.codes[name.lower()])[:: 1 if down else -1]:
                self.wayland.send(self.me, 10, "uu", code, down)
        elif self.version < 6 or name in self.codes:
            self.wayland.send(self.me, 10, "uu", self.codes[name], down)
        else:
            symbol = ord(name) if ord(name) < 256 else 0x01000000 + ord(name)
            self.wayland.send(self.me, 12, "uu", symbol, down)


class Gnome:
    NAME = "org.gnome.Mutter.RemoteDesktop"

    def __init__(self):
        from gi.repository import Gio, GLib

        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.arguments = lambda code, down: GLib.Variant("(ub)", (code, bool(down)))
        self.session = self.call("/org/gnome/Mutter/RemoteDesktop", self.NAME, "CreateSession")[0]
        self.call(self.session, f"{self.NAME}.Session", "Start")
        time.sleep(0.5)

    def call(self, path, interface, method, arguments=None):
        return self.bus.call_sync(self.NAME, path, interface, method, arguments, None, 0, 10_000).unpack()

    def key(self, name, down):
        code = NAMED[name][0] if name in NAMED else ord(name) if ord(name) < 256 else 0x01000000 + ord(name)
        self.call(self.session, f"{self.NAME}.Session", "NotifyKeyboardKeysym", self.arguments(code, down))

    def alive(self):
        return True


def press(keyboard, args):
    def key(name, down):
        keyboard.key(name, down)
        time.sleep(0.012)

    while args:
        word = args.pop(0)
        if word in ("-M", "-m"):
            key(args.pop(0), int(word == "-M"))
            continue
        for name in [args.pop(0)] if word == "-k" else word:
            key(name, 1)
            key(name, 0)


if sys.argv[1] == "serve":
    wayland = Wayland()
    if "zwp_virtual_keyboard_manager_v1" in wayland.globals:
        keyboard = Virtual(wayland)
    elif "org_kde_kwin_fake_input" in wayland.globals:
        keyboard = Kde(wayland)
    else:
        keyboard = wayland = Gnome()
    press(keyboard, ["-k", "Escape"])
    door = socket.socket(socket.AF_UNIX)
    door.bind(SOCKET)
    door.listen()
    while wayland.alive():
        visitor, _ = door.accept()
        try:
            press(keyboard, visitor.recv(65536).decode().split("\0"))
            visitor.send(b"ok")
        except (KeyError, IndexError) as error:
            visitor.send(f"no such key: {error}".encode())
        visitor.close()
else:
    door = socket.socket(socket.AF_UNIX)
    door.connect(SOCKET)
    door.send("\0".join(sys.argv[1:]).encode())
    answer = door.recv(200).decode()
    if answer != "ok":
        sys.exit(answer or "the desktop took the keyboard away")
