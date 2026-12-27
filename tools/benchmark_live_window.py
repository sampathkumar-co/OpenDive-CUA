"""Exercise scoped WGC Live export on an owned window. Never save raw pixels."""
import argparse
import base64
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import threading
import time
import tkinter as tk


def exercise(root, label, binary, window, mode, previous=None, on_frame=None):
    env={k:v for k,v in os.environ.items() if k.upper() not in
         {"OPENDIVE_BLOCK_VISUAL_UPLOAD","OPENDIVE_OPERATOR_CANCEL_EVENT","GEMINI_API_KEY","GOOGLE_API_KEY",
          "OPENDIVE_GEMINI_VOICE_API_KEY"}}
    env["OPENDIVE_OPERATOR_PROTOCOL"]="1"
    if mode=="blocked":
        env["OPENDIVE_BLOCK_VISUAL_UPLOAD"]="1"
    started=time.monotonic()
    result={"mode":mode,"capture_approvals":0,"upload_approvals":0,
            "frames_released":0,"watch_approvals":0,"events":[],"qualification":False}
    source=queue.Queue()
    with subprocess.Popen([str(binary),"adaptive","--operator-live-frame"],stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,
                          creationflags=subprocess.CREATE_NO_WINDOW) as proc:
        def pump(stream, channel):
            for line in stream:
                source.put((channel,line))
        threads=[threading.Thread(target=pump,args=(stream,channel),daemon=True)
                 for stream,channel in ((proc.stdout,"out"),(proc.stderr,"error"))]
        for thread in threads:
            thread.start()

        def send(value):
            try:
                proc.stdin.write((json.dumps(value)+"\n").encode())
                proc.stdin.flush()
            except (BrokenPipeError,OSError):
                pass

        send({"model":"gemini-4-live","window":window,"previous_digest":previous,
              "wait_for_change":mode.startswith("watch")})
        deadline=started+36
        while time.monotonic()<deadline:
            root.update()
            try:
                channel,line=source.get(timeout=.015)
            except queue.Empty:
                if proc.poll() is not None and not any(thread.is_alive() for thread in threads):
                    break
                continue
            if channel=="error" and line.startswith(b"OPENDIVE_APPROVAL "):
                approval=json.loads(line.removeprefix(b"OPENDIVE_APPROVAL "))
                prompt=approval["prompt"]
                permitted=False
                if prompt.startswith("Discover the exact selected visual window? "):
                    permitted=json.loads(prompt.split("? ",1)[1])==window
                elif prompt.startswith("Approve exact scoped visual operation? "):
                    action=json.loads(prompt.split("? ",1)[1])
                    permitted=action["request"]["window"]["pid"]==window["pid"]
                    if action["type"]=="desktop_visual_watch":
                        result["watch_approvals"]+=1
                        if mode=="watch_change":
                            root.after(1100, lambda: label.configure(text="Spectrum verified", bg="#415f48"))
                    elif action["type"]=="desktop_visual_model_image":
                        result["capture_approvals"]+=1
                    else:
                        permitted=False
                elif prompt.startswith("Share this exact captured window image with the active Gemini Live session? "):
                    result["upload_approvals"]+=1
                    permitted=mode!="decline"
                send({"id":approval["id"],"allow":permitted})
            elif channel=="out":
                data=json.loads(line)
                result["events"].append(data.get("event"))
                if data.get("event")=="live_frame_ready":
                    pixels=data["image"]["png_base64"]
                    digest=hashlib.sha256(pixels.encode()).hexdigest()
                    assert data["digest"]==digest and data["input_dispatched"] is False
                    assert base64.b64decode(pixels,validate=True).startswith(b"\x89PNG\r\n\x1a\n")
                    if on_frame and mode=="allowed":
                        on_frame(base64.b64decode(pixels,validate=True))
                    result.update(digest=digest,source=data.get("source"),dimensions=[data["image"]["width"],data["image"]["height"]],
                                  frames_released=result["frames_released"]+1)
                elif data.get("event")=="live_frame_skipped":
                    result["skip_reason"]=data["reason"]
            else:
                result["error"]=line.decode("utf-8","replace").strip()[:320]
        if proc.poll() is None:
            proc.terminate()
        result["exit"]=proc.wait(timeout=5)
    result["elapsed_ms"]=round((time.monotonic()-started)*1000,3)
    return result


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("evidence",type=Path)
    parser.add_argument("--confirmed-free-project", action="store_true")
    parser.add_argument("--audio",type=Path)
    args=parser.parse_args()
    if args.audio and not args.confirmed_free_project:
        parser.error("remote inference requires a confirmed billing-disabled project")
    root=tk.Tk()
    root.title("OpenDive Live WGC Test Surface")
    root.geometry("660x360+100+100")
    label=tk.Label(root,text="Spectrum ready",bg="#233c60",fg="white",font=("Segoe UI",27))
    label.pack(fill="both",expand=True)
    root.update()
    user=ctypes.WinDLL("user32")
    user.GetAncestor.argtypes=[wintypes.HWND,wintypes.UINT]
    user.GetAncestor.restype=wintypes.HWND
    user.GetForegroundWindow.restype=wintypes.HWND
    user.GetClassNameW.argtypes=[wintypes.HWND,wintypes.LPWSTR,ctypes.c_int]
    handle=user.GetAncestor(root.winfo_id(),2)
    class_name=ctypes.create_unicode_buffer(256)
    assert user.GetClassNameW(handle,class_name,len(class_name))
    window={"pid":os.getpid(),"class":class_name.value,"name":root.title()}
    rows=[]
    allowed_images=[]
    try:
        rows.append(exercise(root,label,args.binary,window,"blocked"))
        assert rows[0]["frames_released"]==0 and rows[0]["exit"]!=0
        foreground=user.GetForegroundWindow()==handle
        if foreground:
            for mode in ("decline","allowed","unchanged","watch_idle","watch_change"):
                previous=next((r.get("digest") for r in rows if r["mode"]=="allowed"),None)
                row=exercise(root,label,args.binary,window,mode,previous if mode=="unchanged" else None,
                             on_frame=allowed_images.append if args.audio else None)
                rows.append(row)
                if mode=="decline" and row["upload_approvals"]==0:
                    break
        result={"foreground":foreground,"raw_frame_files_retained":0,"runs":rows,"qualification":False}
        if args.audio and allowed_images:
            from benchmark_live_vision import live
            from voice_live import Config, GeminiLive, VoiceError
            model=GeminiLive(Config("gemini-4-live",compress_context=True),os.environ["GEMINI_API_KEY"],
                             system="Answer the spoken question using the shared image only. If it is missing, say so.")
            allowed_images.clear()
            try:
                model.connect()
                # Capture again after session setup so the uploaded fixture is fresh.
                capture=exercise(root,label,args.binary,window,"allowed",on_frame=allowed_images.append)
                result["fresh_cloud_capture"]=capture
                if allowed_images:
                    output=live(model,("wgc","",(), "visible label",None),allowed_images.pop(),False,
                                args.audio,lead=1.25)
                    output["recognized_fixture_label"]="spectrum verified" in output["output_transcript"].casefold()
                    result["cloud"]=output
            except Exception as error:
                result["cloud_error"]=str(error) if isinstance(error,VoiceError) else type(error).__name__
            finally:
                model.close()
        with args.evidence.open("x",encoding="utf-8") as out:
            json.dump(result,out,indent=2)
            out.write("\n")
        print(json.dumps(result))
    finally:
        root.destroy()


if __name__=="__main__":
    main()
