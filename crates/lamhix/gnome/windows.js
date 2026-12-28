// What Lamhix asks for on the message bus: which windows there are, and to do something
// with one of them. Nothing leaves the computer.
const INTERFACE = `<node><interface name="org.lamhix.Windows">
  <method name="Look"><arg type="s" direction="out"/></method>
  <method name="Act">
    <arg type="t" direction="in"/><arg type="s" direction="in"/>
    <arg type="i" direction="in"/><arg type="i" direction="in"/>
    <arg type="i" direction="in"/><arg type="i" direction="in"/>
    <arg type="b" direction="out"/>
  </method>
</interface></node>`;

const plain = r => ({ x: r.x, y: r.y, width: r.width, height: r.height });

class Windows {
    constructor() {
        this._bus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._bus.export(Gio.DBus.session, '/org/gnome/Shell/Extensions/Lamhix');
    }

    destroy() {
        this._bus.unexport();
    }

    // Those used last come first.
    _all() {
        return global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
    }

    Look() {
        const here = global.workspace_manager.get_active_workspace();
        const windows = this._all().map(w => ({
            id: w.get_id(),
            title: w.get_title() || '',
            classes: [w.get_gtk_application_id() || '', w.get_sandboxed_app_id() || '', w.get_wm_class_instance() || '', w.get_wm_class() || ''],
            pid: w.get_pid(),
            frame: plain(w.get_frame_rect()),
            work: plain(w.get_work_area_current_monitor()),
            active: w.has_focus(),
            away: w.minimized || !w.located_on_workspace(here),
            full: w.is_fullscreen(),
        }));
        const screens = Main.layoutManager.monitors.map((monitor, index) => ({
            whole: plain(monitor),
            work: plain(Main.layoutManager.getWorkAreaForMonitor(index)),
        }));
        return JSON.stringify({ windows, screens, desktop: here.index(), desktops: global.workspace_manager.n_workspaces });
    }

    _unmaximize(window) {
        // GNOME 49 left out the directions.
        if (window.set_unmaximize_flags)
            window.unmaximize();
        else
            window.unmaximize(Meta.MaximizeFlags.BOTH);
    }

    Act(id, what, x, y, width, height) {
        const window = this._all().find(w => w.get_id() === id);
        if (!window)
            return false;
        const now = global.get_current_time();
        switch (what) {
        case 'focus':
            Main.activateWindow(window, now);
            break;
        case 'close':
            window.delete(now);
            break;
        case 'bring':
            window.change_workspace(global.workspace_manager.get_active_workspace());
            window.unminimize();
            break;
        case 'maximize':
            // GNOME 49 left out the directions.
            if (window.set_maximize_flags)
                window.maximize();
            else
                window.maximize(Meta.MaximizeFlags.BOTH);
            break;
        case 'minimize':
            window.minimize();
            break;
        case 'fullscreen':
            if (window.is_fullscreen())
                window.unmake_fullscreen();
            else
                window.make_fullscreen();
            break;
        case 'desktop': {
            const manager = global.workspace_manager;
            const to = manager.get_workspace_by_index(manager.get_active_workspace_index() + x);
            if (!to)
                return false;
            window.change_workspace(to);
            to.activate_with_focus(window, now);
            break;
        }
        case 'unmaximize':
            this._unmaximize(window);
            break;
        case 'put':
            this._unmaximize(window);
            window.move_resize_frame(true, x, y, width, height);
            break;
        default:
            return false;
        }
        return true;
    }
}
