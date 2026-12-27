"""Capture self-owned Windows application fixtures with real widget geometry."""
import base64
import ctypes
import json
import os
from pathlib import Path
import sys
import tkinter as tk
from tkinter import ttk

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tools"))
from g4_native_accuracy_frames import screenshot, user
import win32gui
from win32process import GetWindowThreadProcessId


def button_panel(root):
    root.title("Northgate Review Console")
    panel=ttk.Frame(root,padding=24)
    panel.pack(fill="both",expand=True)
    panel.columnconfigure(0,weight=1)
    ttk.Label(panel,text="Northgate field review",font=("Segoe UI",22)).grid(row=0,columnspan=3,sticky="w")
    ttk.Label(panel,text="Each response applies only to its own batch.").grid(row=1,columnspan=3,sticky="w",pady=(2,26))
    targets={}
    for row,(name,detail) in enumerate((("Cairn batch","Pending evidence review"),
                                       ("Tern batch","Awaiting a replacement record")),start=2):
        info=ttk.Frame(panel,padding=(4,12))
        info.grid(row=row,column=0,sticky="w")
        ttk.Label(info,text=name,font=("Segoe UI",13,"bold")).pack(anchor="w")
        ttk.Label(info,text=detail).pack(anchor="w")
        for col,action in enumerate(("Approve","Return"),start=1):
            button=ttk.Button(panel,text=action,width=13)
            button.grid(row=row,column=col,padx=7,ipady=5)
            targets[name.split()[0].lower()+"-"+action.lower()]=button
    return targets,[
        ("Approve only the batch whose replacement record is pending.","target","tern-approve"),
        ("Send the batch awaiting evidence review back without approving it.","target","cairn-return"),
        ("Approve one batch. I haven't chosen which batch.","ambiguous",None),
        ("Open a PDF report for the Tern batch.","not_found",None),
        ("Undo the last approval for the Cairn batch.","not_found",None),
    ]


def instrument_panel(root):
    root.title("Vale Instrument Rack")
    canvas=tk.Canvas(root,bg="#172625",highlightthickness=0)
    canvas.pack(fill="both",expand=True)
    canvas.create_text(29,45,anchor="w",text="Vale instrument rack",fill="#f7f8ed",font=("Segoe UI",21,"bold"))
    canvas.create_text(30,90,anchor="w",text="Controls act on a single channel.",fill="#c2dcce",font=("Segoe UI",11))
    targets={}
    for row,(label,state) in enumerate((("Pier channel","Live reference"),
                                        ("Grove channel","Standby reference"))):
        y=153+105*row
        canvas.create_rectangle(28,y-29,655,y+39,fill="#263d3c",outline="#426461")
        canvas.create_text(44,y-7,anchor="w",text=label,fill="white",font=("Segoe UI",12,"bold"))
        canvas.create_text(44,y+17,anchor="w",text=state,fill="#b8d1ca",font=("Segoe UI",10))
        for x,action in ((478,"quiet"),(563,"test")):
            rect=(x-23,y-19,x+23,y+25)
            canvas.create_rectangle(*rect,fill="#203133",outline="#79b3a5",width=2)
            if action=="quiet":
                canvas.create_polygon(x-12,y-3,x-7,y-3,x,y-10,x,y+10,x-7,y+3,x-12,y+3,
                                      fill="",outline="#e9f8ed",width=2)
                canvas.create_line(x+4,y-5,x+12,y+5,fill="#e9f8ed",width=2)
                canvas.create_line(x+4,y+5,x+12,y-5,fill="#e9f8ed",width=2)
            else:
                canvas.create_line(x-12,y+1,x-5,y+7,x+10,y-8,fill="#e9f8ed",width=3)
            targets[label.split()[0].lower()+"-"+action]=(canvas,rect)
    canvas.create_text(31,345,anchor="w",text="Speaker mark: silence output    Check mark: run diagnostics",
                       fill="#c2dcce",font=("Segoe UI",11))
    return targets,[
        ("Silence the standby reference without disturbing the live channel.","target","grove-quiet"),
        ("Run diagnostics only on the live reference.","target","pier-test"),
        ("Silence one channel. I haven't said which.","ambiguous",None),
        ("Open a channel to set the sample rate to 48 kilohertz.","not_found",None),
        ("Turn both outputs off using a single global control.","not_found",None),
    ]


def show_window(root):
    root.update_idletasks()
    root.deiconify()
    root.update()
    # The Tk client HWND has a distinct top-level Win32 wrapper.
    return win32gui.GetAncestor(root.winfo_id(),2)


def capture(root,build,layout,geometry):
    root.withdraw()
    for child in root.winfo_children():
        child.destroy()
    root.geometry(geometry)
    targets,queries=build(root)
    window=show_window(root)
    assert GetWindowThreadProcessId(window)[1]==os.getpid()
    png,size,(left,top)=screenshot(window)
    rows=[]
    for query,status,key in queries:
        rect=None
        if key is not None:
            item=targets[key]
            if isinstance(item,tuple):
                widget,box=item
            else:
                widget=item
                box=(0,0,widget.winfo_width(),widget.winfo_height())
            x,y=widget.winfo_rootx()-left,widget.winfo_rooty()-top
            l,t,r,b=box
            rect=[l+x,t+y,r+x,b+y]
            assert 0<=rect[0]<rect[2]<=size[0] and 0<=rect[1]<rect[3]<=size[1],rect
        rows.append(dict(layout=layout,query=query,expected=status,box=rect,size=size,
                         png=base64.b64encode(png).decode("ascii")))
    return rows


if __name__=="__main__":
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        sys.exit("physical test opt-in required")
    assert user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    root=tk.Tk()
    try:
        rows=capture(root,button_panel,"review_panel","682x362+100+100")
        rows+=capture(root,instrument_panel,"instrument_panel","682x386+100+100")
    finally:
        root.destroy()
    Path(sys.argv[1]).write_text(json.dumps(rows),encoding="utf8")
    print("Captured 10 judgments from two new self-owned Windows application windows.")
