"""Experimental local duplex helper. Opens audio only after visible consent.
No cloud calls, raw recording, partial-text authority, automatic resume, or approvals.
"""
import os
import queue
import sys
import threading
import time
import wave
from pathlib import Path
import numpy as np
from g5_session import Session, SR, HOP

def main():
    if sys.argv[1:] != ['--live-local-mic']:
        return 2
    import tkinter as tk
    root=tk.Tk()
    root.title('OpenDive experimental duplex voice')
    root.geometry('510x210')
    label=tk.Label(root,text='Microphone OFF. Start permits local continuous listening\nand playback for one task, at most 120 seconds.',wraplength=480)
    label.pack(pady=15)
    ended=threading.Event()
    emit_lock=threading.Lock()
    fault=threading.Event()
    state={'session':None,'thread':None}
    def emit(line):
        with emit_lock:
            if ended.is_set(): return
            if line=='STOP': ended.set()
            print(line,flush=True)
    def stop():
        # Do not wait for model, device, or UI cleanup.
        s=state['session']
        if s is None: emit('STOP')
        else: s.stop()
    def worker():
        try:
            import sounddevice as sd
            import vosk
            from g57_dtln import DTLN
            assets=Path(os.environ['OPENDIVE_VOICE_ASSETS'])
            if not assets.is_absolute(): raise ValueError('absolute assets path required')
            vosk.SetLogLevel(-1)
            model=vosk.Model(str(assets/'vosk-model-small-en-us-0.15'))
            rec=vosk.KaldiRecognizer(model,SR)
            with wave.open(str(assets/'ack.wav'),'rb') as wav:
                if (wav.getnchannels(),wav.getsampwidth(),wav.getframerate())!=(1,2,SR) or not 0<wav.getnframes()<=5*SR:
                    raise ValueError('invalid local acknowledgement WAV')
                reply=np.frombuffer(wav.readframes(wav.getnframes()),dtype='<i2').astype(np.float32)/32768
            s=Session(DTLN(assets/'dtln_aec_128').stream(),rec,reply,emit)
            state['session']=s
            packets=queue.Queue(maxsize=8)
            def callback(indata,outdata,frames,clock,status):
                outdata.fill(0)
                if ended.is_set() or s.stopped.is_set() or fault.is_set(): return
                try:
                    if status or frames!=HOP: raise RuntimeError('audio discontinuity')
                    output=s.render()
                    outdata[:,0]=output
                    packets.put_nowait((clock.inputBufferAdcTime,clock.outputBufferDacTime,indata[:,0].copy(),output))
                except Exception:
                    outdata.fill(0)
                    fault.set()
            if ended.is_set(): return
            deadline=time.monotonic()+120
            with sd.Stream(samplerate=SR,blocksize=HOP,channels=1,dtype='float32',callback=callback):
                while not ended.is_set():
                    if fault.is_set() or time.monotonic()>=deadline: break
                    try: packet=packets.get(timeout=.02)
                    except queue.Empty: continue
                    s.feed(*packet)
        except Exception as e:
            # Only type names; never log audio, transcript, file contents, or paths.
            print('duplex helper fault: '+type(e).__name__,file=sys.stderr,flush=True)
        finally: stop()
    def start():
        if state['thread'] is not None or ended.is_set(): return
        start_button.config(state='disabled')
        label.config(text='Local microphone requested. Stop task ends the session.\nReview the exact action in the console.')
        state['thread']=threading.Thread(target=worker,daemon=True)
        state['thread'].start()
    def poll():
        if ended.is_set(): root.destroy()
        else: root.after(25,poll)
    start_button=tk.Button(root,text='Start local microphone',command=start)
    start_button.pack(pady=4)
    tk.Button(root,text='Stop task / microphone',command=stop).pack(pady=4)
    root.protocol('WM_DELETE_WINDOW',stop)
    root.after(120000,stop)
    root.after(25,poll)
    root.mainloop()
    stop()
    return 0
if __name__=='__main__': sys.exit(main())
