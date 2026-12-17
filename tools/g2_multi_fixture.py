"""Disposable multi-control GTK app. stdin is a read-only state oracle."""
import json,sys,gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk,GLib
window=Gtk.Window(title="OpenDive multi fixture")
box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
window.add(box)
button=Gtk.Button(label="Count action")
count=0
def clicked(_):
    global count
    count+=1
button.connect("clicked",clicked)
box.pack_start(button,False,False,0)
check=Gtk.CheckButton(label="Option")
box.pack_start(check,False,False,0)
single=Gtk.Entry()
single.get_accessible().set_name("Single line")
box.pack_start(single,False,False,0)
multi=Gtk.TextView()
multi.get_accessible().set_name("Multi line")
box.pack_start(multi,True,True,0)
password=Gtk.Entry()
password.set_visibility(False)
password.set_text("PRIVATE_MULTI_CANARY")
box.pack_start(password,False,False,0)
def query(source,condition):
    line=sys.stdin.readline()
    if not line:return False
    if line.strip()!="STATE":return False
    # Observe after normal queued GTK/accessibility events. Use standard idle
    # priority rather than LOW, which may starve behind other idle sources.
    # Keep the independent full-state comparison and existing caller deadline.
    def snapshot():
        b=multi.get_buffer()
        print(json.dumps({"count":count,"checked":check.get_active(),"single":single.get_text(),
                          "multi":b.get_text(b.get_start_iter(),b.get_end_iter(),True),
                          "password":password.get_text()},ensure_ascii=False),flush=True)
        return False
    GLib.idle_add(snapshot,priority=GLib.PRIORITY_DEFAULT_IDLE)
    return True
GLib.io_add_watch(sys.stdin,GLib.IO_IN|GLib.IO_HUP,query)
window.connect("destroy",Gtk.main_quit)
window.show_all()
print("READY",flush=True)
Gtk.main()
