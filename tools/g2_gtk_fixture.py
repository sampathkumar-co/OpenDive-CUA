"""Real GTK fixture, separate from OpenDive. No user desktop or input injection."""
import gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk
window=Gtk.Window(title="OpenDive G2 Fixture")
box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
window.add(box)
button=Gtk.Button(label="Verify fixture")
count=0
def clicked(widget):
    global count
    count+=1
    widget.set_label(f"Verified {count}")
    print(f"CLICK {count}",flush=True)
button.connect("clicked",clicked)
box.pack_start(button,False,False,0)
entry=Gtk.Entry()
entry.set_visibility(False)
entry.set_text("PRIVATE_FIXTURE_CANARY_752")
box.pack_start(entry,False,False,0)
window.connect("destroy",Gtk.main_quit)
window.show_all()
print("READY",flush=True)
Gtk.main()
