#!/usr/bin/env python3
"""Local GTK4 ScreenCast permission tester. Requires python-gobject and GTK4."""
import json
import os
from pathlib import Path
import subprocess
import sys
import uuid

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, Gtk

PORTAL = "org.freedesktop.portal.Desktop"
BASE = "/org/freedesktop/portal/desktop"
CAST = "org.freedesktop.portal.ScreenCast"
TYBAR = "org.freedesktop.impl.portal.desktop.tybar"
V = GLib.Variant


def niri_environment():
    env = os.environ.copy()
    if env.get("NIRI_SOCKET") and Path(env["NIRI_SOCKET"]).is_socket():
        return env
    runtime = Path(GLib.get_user_runtime_dir())
    display = Path(env.get("WAYLAND_DISPLAY", "")).name
    prefix = f"niri.{display}." if display else "niri."
    sockets = [path for path in runtime.glob("niri.*.sock")
               if path.name.startswith(prefix) and path.is_socket()]
    if not sockets:
        raise OSError("No Niri IPC socket found for this Wayland session.")
    if len(sockets) > 1:
        raise OSError("Multiple Niri sockets found. Set NIRI_SOCKET to select a session.")
    env["NIRI_SOCKET"] = str(sockets[0])
    return env


def niri_query(kind, env):
    result = subprocess.run(["niri", "msg", "-j", kind], env=env, timeout=2,
                            capture_output=True, text=True)
    if result.returncode:
        raise OSError(result.stderr.strip() or f"Niri could not list {kind}.")
    return json.loads(result.stdout)


class Tester:
    def __init__(self, app):
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.owner = self.bus.get_unique_name()[1:].replace(".", "_")
        self.session = self.request = None
        self.response = self.closed = 0
        self.generation = 0
        self.win = Gtk.ApplicationWindow(application=app, title="Screen sharing test")
        self.win.set_default_size(440, 290)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        for side in ("top", "bottom", "start", "end"):
            getattr(box, "set_margin_" + side)(24)
        self.win.set_child(box)
        title = Gtk.Label(label="Test screen sharing", xalign=0)
        title.add_css_class("title-1")
        box.append(title)
        box.append(Gtk.Label(label="Live previews stay local. No video is saved or transmitted.",
                             xalign=0, wrap=True))
        self.multiple = Gtk.CheckButton(label="Allow multiple sources")
        box.append(self.multiple)
        self.status = Gtk.Label(label="Request a real session or preview real sources locally.",
                                wrap=True, xalign=0, max_width_chars=48, vexpand=True)
        box.append(self.status)
        row = Gtk.Box(spacing=8)
        box.append(row)
        self.buttons = []
        for label, action in [("Request access", self.start), ("Preview sources", self.simulate),
                              ("Stop", self.stop)]:
            button = Gtk.Button(label=label)
            button.connect("clicked", lambda _, fn=action: fn())
            row.append(button)
            self.buttons.append(button)
        self.buttons[0].add_css_class("suggested-action")
        self.buttons[2].set_sensitive(False)
        self.win.connect("close-request", self.quit)
        self.win.present()

    def busy(self, active):
        for widget in [*self.buttons[:2], self.multiple]:
            widget.set_sensitive(not active)
        self.buttons[2].set_sensitive(active)

    def call(self, dest, path, interface, method, args, done):
        generation = self.generation

        def finish(bus, result):
            try:
                reply = bus.call_finish(result).unpack()
                if generation == self.generation:
                    done(*reply)
            except GLib.Error as error:
                if generation == self.generation:
                    self.stop(error.message)
        self.bus.call(dest, path, interface, method, args, None,
                      Gio.DBusCallFlags.NONE, 300000, None, finish)

    def start(self):
        self.busy(True)
        self.status.set_text("Checking the desktop portal…")
        self.call(PORTAL, BASE, "org.freedesktop.DBus.Properties", "Get",
                  V("(ss)", (CAST, "AvailableSourceTypes")), self.create)

    def create(self, types):
        self.types = types & 3
        if not self.types:
            self.stop("The desktop portal reports no displays or windows. Try Preview sources.")
            return
        token = "session_" + uuid.uuid4().hex
        self.session = f"{BASE}/session/{self.owner}/{token}"
        self.step("CreateSession", (), {"session_handle_token": V("s", token)}, self.select)

    def step(self, method, fields, options, done):
        token = "request_" + uuid.uuid4().hex
        self.request = f"{BASE}/request/{self.owner}/{token}"
        options["handle_token"] = V("s", token)
        self.status.set_text(f"Waiting for {method}…")
        path = self.request

        def response(bus, sender, obj, interface, signal, params):
            if self.request != path:
                return
            self.unsubscribe("response")
            self.request = None
            code, results = params.unpack()
            if code:
                self.stop("Permission cancelled." if code == 1 else f"{method} failed ({code}).")
            else:
                done(results)

        self.response = self.bus.signal_subscribe(
            PORTAL, "org.freedesktop.portal.Request", "Response", path, None,
            Gio.DBusSignalFlags.NONE, response)
        signature = {"CreateSession": "(a{sv})", "SelectSources": "(oa{sv})",
                     "Start": "(osa{sv})"}[method]
        self.call(PORTAL, BASE, CAST, method, V(signature, (*fields, options)), lambda _: None)

    def select(self, results):
        self.session = results["session_handle"]
        self.closed = self.bus.signal_subscribe(
            PORTAL, "org.freedesktop.portal.Session", "Closed", self.session, None,
            Gio.DBusSignalFlags.NONE, lambda *_: self.stop("Session ended by desktop."))
        self.step("SelectSources", (self.session,), {
            "types": V("u", self.types), "multiple": V("b", self.multiple.get_active())
        }, self.begin)

    def begin(self, results):
        self.step("Start", (self.session, ""), {}, self.granted)

    def granted(self, results):
        streams = results.get("streams", [])
        if not streams:
            self.stop("No streams returned.")
            return
        nodes = ", ".join(str(node) for node, _ in streams)
        self.status.set_text(f"Permission granted. PipeWire nodes: {nodes}. Press Stop to release.")

    def simulate(self):
        self.busy(True)
        self.buttons[2].set_sensitive(False)
        self.status.set_text("Local preview only. Select a source or press Escape in Tybar.")
        try:
            env = niri_environment()
            sources = []
            for name, output in niri_query("outputs", env).items():
                size = output.get("logical")
                if size:
                    sources.append(f"Display · {name} · {size['width']}×{size['height']}")
            for window in niri_query("windows", env):
                sources.append(f"Window · {window.get('app_id') or ''} · "
                               f"{window.get('title') or ''} · #{window['id']}")
            if not sources:
                self.stop("Niri reported no sources.")
                return
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            self.stop(str(error))
            return

        def ready(xml):
            def picked(value):
                names = [value] if isinstance(value, str) else value
                self.stop("Local selection: " + ", ".join(names) if names else "Preview cancelled.")
            if 'name="ChooseCast"' in xml:
                self.call(TYBAR, BASE, "io.github.tybar.Pickers", "ChooseCast",
                          V("(sasb)", ("/test/" + uuid.uuid4().hex, sources,
                                       self.multiple.get_active())), picked)
            else:
                self.status.set_text("Installed Tybar supports single selection. Escape cancels.")
                self.call(TYBAR, BASE, "io.github.tybar.Pickers", "ShareScreen",
                          V("(as)", (sources,)), picked)
        self.call(TYBAR, BASE, "org.freedesktop.DBus.Introspectable", "Introspect", None, ready)

    def unsubscribe(self, field):
        sub = getattr(self, field)
        if sub:
            self.bus.signal_unsubscribe(sub)
            setattr(self, field, 0)

    def stop(self, message="Session stopped."):
        self.generation += 1
        self.unsubscribe("response")
        self.unsubscribe("closed")
        for path, kind in [(self.request, "Request"), (self.session, "Session")]:
            if path:
                self.bus.call(PORTAL, path, "org.freedesktop.portal." + kind, "Close",
                              None, None, Gio.DBusCallFlags.NONE, 3000, None, None)
        self.session = self.request = None
        self.status.set_text(message)
        self.busy(False)

    def quit(self, *_):
        self.stop()
        self.bus.flush_sync(None)
        return False


def activate(app):
    app.tester = Tester(app)
    if "--simulate" in sys.argv:
        GLib.timeout_add(450, app.tester.simulate)
    elif "--request" in sys.argv:
        app.tester.start()


if __name__ == "__main__":
    app = Gtk.Application(application_id="io.github.tybar.ScreenShareTest",
                          flags=Gio.ApplicationFlags.NON_UNIQUE)
    app.connect("activate", activate)
    sys.exit(app.run(sys.argv[:1]))
