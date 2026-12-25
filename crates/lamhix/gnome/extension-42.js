const { Gio, Meta } = imports.gi;
const Main = imports.ui.main;

/* windows.js */

class Lamhix {
    enable() {
        this._windows = new Windows();
    }

    disable() {
        this._windows.destroy();
        this._windows = null;
    }
}

function init() {
    return new Lamhix();
}
