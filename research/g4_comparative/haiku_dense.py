"""A dense, self-owned Windows production-console fixture."""
import ctypes
import json
import os
from pathlib import Path
import sys
import tkinter as tk
from tkinter import ttk

from native_panels import capture, user


def console(root):
    root.title("Bayline Color and Render Console")
    main=ttk.Frame(root,padding=12)
    main.pack(fill="both",expand=True)
    ttk.Label(main,text="Bayline Color and Render Console",font=("Segoe UI",17,"bold")).pack(anchor="w")
    ttk.Label(main,text="Sequence / Satellite approach   •   Delivery master draft").pack(anchor="w",pady=(1,8))
    bar=ttk.Frame(main)
    bar.pack(fill="x")
    targets={}
    for name in ("Snapshots","History","Compare","Scopes","Conform","Queue"):
        widget=ttk.Button(bar,text=name,width=12)
        widget.pack(side="left",padx=(0,4))
        targets[name.lower()]=widget
    middle=ttk.Frame(main)
    middle.pack(fill="both",expand=True,pady=10)
    middle.columnconfigure(0,weight=5)
    middle.columnconfigure(1,weight=3)
    list_area=ttk.LabelFrame(middle,text="Shot registry",padding=7)
    list_area.grid(row=0,column=0,sticky="nsew",padx=(0,8))
    table=ttk.Treeview(list_area,columns=("grade","range","state","layers"),height=8)
    table.pack(fill="x",expand=True)
    for name,width,text in (("#0",89,"Clip"),("grade",78,"Grade"),("range",68,"Range"),("state",104,"State"),("layers",50,"Nodes")):
        table.column(name,width=width,minwidth=35)
        table.heading(name,text=text)
    for index,state in enumerate(("Approved","Check levels","Draft","Deferred","Draft","Ready","Approved","Check levels")):
        table.insert("","end",text=f"SAT-{145+8*index}",values=(f"Pass {1+index%3}",f"{16+index}s",state,3+index%4))
    inspect=ttk.LabelFrame(middle,text="Review monitors",padding=7)
    inspect.grid(row=0,column=1,sticky="nsew")
    scopes=tk.Canvas(inspect,width=333,height=176,bg="#14212c",highlightthickness=0)
    scopes.pack(fill="x")
    for y in (28,58,88,118,148):
        scopes.create_line(14,y,321,y,fill="#294252")
    for offset,(color,phase) in enumerate((("#dfd374",0),("#82d7b9",4),("#8aacdf",7))):
        trace=[v for x in range(14,320,5) for v in (x,70+offset*10+((x+phase*x)%43)-abs(28-x%56))]
        scopes.create_line(*trace,fill=color,width=2,smooth=True)
    for row,(left,right) in enumerate((("Reference preview","Candidate preview"),("Reference grade","Candidate grade"))):
        pair=ttk.Frame(inspect)
        pair.pack(fill="x",pady=(8,0))
        for col,label in enumerate((left,right)):
            area=ttk.Frame(pair,padding=(1,1))
            area.grid(row=0,column=col,padx=(2,14),sticky="w")
            ttk.Label(area,text=label).pack(anchor="w")
            button=ttk.Button(area,text="Reset",width=13)
            button.pack(anchor="w")
            targets[label.lower()]=button
    footer=tk.Canvas(main,height=120,bg="#20242d",highlightthickness=0)
    footer.pack(fill="x")
    footer.create_text(14,18,text="Audio monitoring",anchor="w",fill="#eceef5",font=("Segoe UI",11,"bold"))
    for row,channel in enumerate(("Director return","Editor foldback")):
        y=52+37*row
        footer.create_text(14,y,text=channel,anchor="w",fill="#d9e1eb",font=("Segoe UI",10))
        for n in range(27):
            x=207+12*n
            footer.create_rectangle(x,y-4,x+7,y+4,fill="#79c3ac" if n<18-row*5 else "#3a4351",outline="")
        x=584
        rect=(x-17,y-14,x+17,y+14)
        footer.create_rectangle(*rect,fill="#384451",outline="#85a0b0")
        footer.create_polygon(x-9,y-2,x-5,y-2,x,y-7,x,y+7,x-5,y+2,x-9,y+2,fill="",outline="#e7eef6")
        footer.create_line(x+3,y-4,x+9,y+4,fill="#e7eef6")
        footer.create_line(x+3,y+4,x+9,y-4,fill="#e7eef6")
        targets[channel.lower()]=(footer,rect)
    return targets,[
        ("Open the view with earlier versions of the selected shot.","target","history"),
        ("Add the delivery master to pending render work.","target","queue"),
        ("Restore the candidate grade without resetting the reference grade.","target","candidate grade"),
        ("Reset just the reference preview and leave the candidate preview alone.","target","reference preview"),
        ("Mute the editor's audio monitoring feed and leave the director feed on.","target","editor foldback"),
        ("Mute the director's monitoring feed only.","target","director return"),
        ("Reset a preview. I haven't chosen which preview.","ambiguous",None),
        ("Silence one audio monitor, whichever I select later.","ambiguous",None),
        ("Import a new LUT from a local file using the visible controls.","not_found",None),
        ("Publish the sequence to an external delivery destination.","not_found",None),
        ("Export the current scope view as a PNG using a visible control.","not_found",None),
        ("Rename the entire delivery sequence from this view.","not_found",None),
    ]


if __name__=="__main__":
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        sys.exit("physical test opt-in required")
    assert user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    root=tk.Tk()
    try:
        rows=capture(root,console,"render_console","980x650+100+100")
    finally:
        root.destroy()
    Path(sys.argv[1]).write_text(json.dumps(rows),encoding="utf8")
    if len(sys.argv)>2:
        import base64
        Path(sys.argv[2]).write_bytes(base64.b64decode(rows[0]["png"],validate=True))
