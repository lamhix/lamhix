import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

/* windows.js */

export default class Lamhix extends Extension {
    enable() {
        this._windows = new Windows();
    }

    disable() {
        this._windows.destroy();
        this._windows = null;
    }
}
