"""Generated text on owned native Windows dialogs."""
import ctypes
import json
import os
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tools"))
from g4_native_accuracy_frames import sample,user

CASES=[
 ("Northwind Layout Preview","Preview renderer did not finish. The original scene is unchanged.",0x35,[
   ("Attempt to render the preview again.","target",4),
   ("Stop trying to render the preview.","target",2),
   ("Open a detailed renderer log.","not_found",None),
   ("Dismiss using a button. I have not chosen whether to try the render again or stop.","ambiguous",None),
 ]),
 ("Cobalt Timeline Import","One entry in the imported history could not be read.",0x12,[
   ("Continue the import by skipping just the unreadable entry.","target",5),
   ("Stop the import entirely.","target",3),
   ("Find a control to select a replacement history file.","not_found",None),
   ("Select the button that doesn't retry. I have not decided whether to stop or skip.","ambiguous",None),
 ]),
 ("Juniper Color Batch","Apply this palette to the five active sketches?",0x23,[
   ("Close this dialog with the palette unapplied. I have not picked a final answer or cancellation.","ambiguous",None),
   ("Apply the palette to the selected sketches.","target",6),
   ("Return to the previous view without committing an answer.","target",2),
   ("Apply the palette to inactive sketches only.","not_found",None),
 ]),
]

if __name__=="__main__":
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        sys.exit("physical test opt-in required")
    assert user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    rows=[]
    for caption,text,flags,queries in CASES:
        rows.extend(sample(lambda:user.MessageBoxW(None,text,caption,flags),queries))
    Path(sys.argv[1]).write_text(json.dumps(rows),encoding="utf8")
