"""Optional local click-to-record / click-to-finish / review helper.
No microphone on launch; no playback during capture, recording stays in RAM.
No automatic STOP based on model text; independent stop button always available.
This is not a full-duplex replacement.
"""
import os,sys,threading,queue
from pathlib import Path
import numpy as np
from g5_session import SR
from g5_complete_turn import Review,MAX_SECONDS,whisper_text

def main():
    if sys.argv[1:]!=["--live-local-mic"]:return 2
    import tkinter as tk
    import sounddevice as sd
    from faster_whisper import WhisperModel
    assets=Path(os.environ["OPENDIVE_VOICE_ASSETS"])
    modeldir=assets/"faster-whisper-small.en"
    if not assets.is_absolute() or not modeldir.is_dir():raise ValueError("explicit local model required")
    root=tk.Tk();root.title("OpenDive reviewed local voice")
    label=tk.Label(root,text="Microphone OFF. Start an explicit speech turn.",wraplength=500);label.pack(padx=16,pady=12)
    review=Review(lambda line:print(line,flush=True))
    model=None;stream=None;blocks=[];samples=0;lock=threading.Lock();fault=False
    results=queue.Queue(maxsize=1);busy=False
    def close_input():
        nonlocal stream
        s=stream;stream=None
        if s is not None:
            try:s.abort()
            finally:s.close()
    def stop():
        # Stop authority is independent of model, UI capture and audio cleanup.
        review.stop()
        try:close_input()
        finally:root.destroy()
    def callback(indata,frames,clock,status):
        nonlocal samples,fault
        with lock:
            if status or samples+frames>MAX_SECONDS*SR:
                fault=True;raise sd.CallbackAbort
            blocks.append(indata[:,0].copy());samples+=frames
    def start():
        nonlocal stream,samples,fault
        if busy or stream is not None or review.stopped:return
        review.discard();confirm.config(state="disabled")
        with lock:blocks.clear();samples=0;fault=False
        try:
            stream=sd.InputStream(samplerate=SR,channels=1,dtype="float32",callback=callback,blocksize=512)
            stream.start()
        except Exception:
            close_input();label.config(text="Microphone unavailable. No speech accepted.");return
        begin.config(state="disabled");finish.config(state="normal")
        label.config(text="Recording locally. Finish when your complete sentence is spoken.")
    def end_turn():
        nonlocal busy
        if stream is None:return
        close_input();finish.config(state="disabled")
        with lock:
            valid=not fault and samples>0
            signal=np.concatenate(blocks) if valid else None
            blocks.clear()
        if not valid:
            begin.config(state="normal");label.config(text="Incomplete or overlong capture discarded.");return
        busy=True;label.config(text="Microphone OFF. Recognizing the complete turn locally.")
        def work():
            nonlocal model
            try:
                if model is None:model=WhisperModel(str(modeldir),device="cpu",compute_type="int8",local_files_only=True,cpu_threads=2)
                results.put_nowait((True,whisper_text(model,signal)))
            except Exception:results.put_nowait((False,""))
        threading.Thread(target=work,daemon=True).start()
    def accept():
        if review.confirm():
            confirm.config(state="disabled")
            if review.stopped:
                root.destroy();return
            label.config(text="Request sent. Review exact computer action in the console. You may record a STOP turn.")
        begin.config(state="normal")
    def poll():
        nonlocal busy
        if stream is not None and fault:
            end_turn()
        try:ok,text=results.get_nowait()
        except queue.Empty:pass
        else:
            busy=False;candidate=review.stage(text) if ok else None
            if candidate is None:
                label.config(text="No supported turn proposal. Nothing sent.")
                begin.config(state="normal")
            else:
                label.config(text="Review recognized speech: "+text+"\nConfirm only if it matches your complete intention.")
                confirm.config(state="normal");begin.config(state="normal")
        if not review.stopped:root.after(40,poll)
    begin=tk.Button(root,text="Start local speech turn",command=start);begin.pack(pady=3)
    finish=tk.Button(root,text="Finish speech turn",command=end_turn,state="disabled");finish.pack(pady=3)
    confirm=tk.Button(root,text="Confirm reviewed transcript",command=accept,state="disabled");confirm.pack(pady=3)
    tk.Button(root,text="Stop task immediately",command=stop).pack(pady=3)
    root.protocol("WM_DELETE_WINDOW",stop);root.after(120000,stop);root.after(40,poll)
    root.mainloop()
    review.stop()
    return 0
if __name__=="__main__":sys.exit(main())
