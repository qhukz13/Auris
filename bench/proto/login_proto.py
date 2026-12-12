#!/usr/bin/env python3
"""Phase 0 prototype: does Google sign-in work in a WebKitGTK window?

Opens Google's normal sign-in page in an ephemeral WebKitGTK view. Once the flow
lands on music.youtube.com with a SAPISID cookie, writes the youtube.com cookies as a
Cookie header to OUT (mode 0600) and exits. Cookie values are never printed.
Usage: login_proto.py OUT
"""
import os
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
gi.require_version("Soup", "3.0")
from gi.repository import Gtk, WebKit2  # noqa: E402

OUT = sys.argv[1]
LOGIN = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F"

ctx = WebKit2.WebContext.new_ephemeral()
view = WebKit2.WebView(web_context=ctx)
cm = ctx.get_website_data_manager().get_cookie_manager()


def got(mgr, res):
    cookies = mgr.get_cookies_finish(res)
    names = [c.get_name() for c in cookies]
    if "SAPISID" not in names:
        print("on music.youtube.com but not signed in yet", file=sys.stderr)
        return
    header = "; ".join(f"{c.get_name()}={c.get_value()}" for c in cookies)
    fd = os.open(OUT, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(header)
    print(f"signed in: saved {len(cookies)} cookies ({', '.join(sorted(names))[:300]})", file=sys.stderr)
    Gtk.main_quit()


def changed(v, _p):
    uri = v.get_uri() or ""
    print("at", uri.split("?")[0], file=sys.stderr)
    if uri.startswith("https://music.youtube.com/"):
        cm.get_cookies("https://music.youtube.com/", None, got)


view.connect("notify::uri", changed)
view.connect("load-changed", lambda v, e: e == WebKit2.LoadEvent.FINISHED and changed(v, None))
win = Gtk.Window(title="Auris prototype — sign in to YouTube Music")
win.set_default_size(520, 720)
win.add(view)
win.connect("destroy", Gtk.main_quit)
win.show_all()
view.load_uri(LOGIN)
Gtk.main()
