#!/usr/bin/env python3
"""Phase 0 prototype: WebKitGTK 4.1 memory under different architectures.

Modes:
  blank            empty page (WebKitGTK floor)
  ytm VIDEO_ID     the full music.youtube.com web app playing a song (approach 1)
  audio URL        minimal local page with an <audio> element streaming URL (approach 2)

The UI process here is Python+PyGObject, so its own number overstates what a Rust
shell would use; the WebKit child processes are what this prototype is for.
"""
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import GLib, Gtk, WebKit2  # noqa: E402

mode = sys.argv[1]
arg = sys.argv[2] if len(sys.argv) > 2 else ""

ctx = WebKit2.WebContext.new_ephemeral()
ctx.set_cache_model(WebKit2.CacheModel.DOCUMENT_VIEWER)
policies = WebKit2.WebsitePolicies(autoplay=WebKit2.AutoplayPolicy.ALLOW)
view = WebKit2.WebView(web_context=ctx, website_policies=policies)
settings = view.get_settings()
settings.set_property("hardware-acceleration-policy", WebKit2.HardwareAccelerationPolicy.NEVER)

if mode == "blank":
    view.load_html("<html><body>blank</body></html>", "about:blank")
elif mode == "ytm":
    view.load_uri(f"https://music.youtube.com/watch?v={arg}")
elif mode == "audio":
    page = f"""<html><body><audio id=a autoplay controls src="{GLib.markup_escape_text(arg)}"></audio>
    <script>a.play().catch(e=>document.title='ERR '+e)</script></body></html>"""
    view.load_html(page, "http://localhost/")
else:
    sys.exit("unknown mode")

def probe():
    js = "(()=>{const m=document.querySelector('audio,video');return m?(m.currentTime.toFixed(1)+' paused='+m.paused+' err='+(m.error&&m.error.code)):'no-media'})()"

    def done(v, res):
        try:
            print("probe:", v.evaluate_javascript_finish(res).to_string(), file=sys.stderr, flush=True)
        except Exception as e:  # noqa: BLE001
            print("probe error:", e, file=sys.stderr, flush=True)

    view.evaluate_javascript(js, -1, None, None, None, done)
    return True


GLib.timeout_add_seconds(10, probe)

win = Gtk.Window(title="auris-proto")
win.set_default_size(1000, 700)
win.add(view)
win.connect("destroy", Gtk.main_quit)
win.show_all()
Gtk.main()
