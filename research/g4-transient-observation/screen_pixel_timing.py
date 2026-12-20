"""Compare WGC against independently sampled desktop pixels in the owned pulse probe.

The producer event supplies time and tile location only. Desktop pixels are
read separately and reduced to black/white/other observations. The compositor
and the physical panel may present at different times.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
from queue import Empty, SimpleQueue
import sys
from threading import Event, Thread
from time import perf_counter_ns

import win32gui as gui

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tools"))
import test_g4_fullhd_watch as pulse


def sample(edges, measurements, done):
    user=pulse.u
    user.GetWindowDisplayAffinity.argtypes=[W.HWND,C.POINTER(W.DWORD)]
    user.GetWindowDisplayAffinity.restype=W.BOOL
    previous=user.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    if not previous:
        measurements.append({"unavailable":"per-monitor DPI context unavailable"})
        return
    state=None
    try:
        while not done.is_set():
            try:
                while True:
                    state=edges.get_nowait()
            except Empty:
                pass
            if state is None:
                done.wait(.001)
                continue
            hwnd,index,phase,started=state
            if perf_counter_ns()-started>30_000_000 or gui.GetForegroundWindow()!=hwnd:
                done.wait(.001)
                continue
            affinity=W.DWORD()
            if not user.GetWindowDisplayAffinity(hwnd,C.byref(affinity)) or affinity.value:
                done.wait(.001)
                continue
            x,y,_=pulse.PULSES[index]
            point=gui.ClientToScreen(hwnd,(x+16,y+16))
            reference=gui.ClientToScreen(hwnd,(x+16,y+48))
            if gui.WindowFromPoint(point)!=hwnd or gui.WindowFromPoint(reference)!=hwnd:
                done.wait(.001)
                continue
            dc=gui.GetDC(0)
            try:
                before=perf_counter_ns()
                sample_color=gui.GetPixel(dc,*point)
                reference_color=gui.GetPixel(dc,*reference)
                after=perf_counter_ns()
            finally:
                gui.ReleaseDC(0,dc)
            if (gui.GetForegroundWindow()==hwnd and gui.WindowFromPoint(point)==hwnd
                    and gui.WindowFromPoint(reference)==hwnd):
                color={0:"black",0xFFFFFF:"white"}.get(sample_color,"unclassifiable")
                measurements.append({"tile_index":index,"producer_phase":phase,"read_start_ns":before,
                                     "read_end_ns":after,"color":color,
                                     "white_reference":reference_color==0xFFFFFF})
            done.wait(.001)
    except Exception as error:
        measurements.append({"sampling_error":str(error)[:180]})
    finally:
        user.SetThreadDpiAwarenessContext(previous)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary",type=Path)
    p.add_argument("observations",type=Path)
    args=p.parse_args()
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        p.error("physical validation of the owned fixture must be explicitly enabled")
    binary=args.binary.resolve(strict=True)
    if args.observations.exists():
        p.error("observations already exist")
    done=Event()
    edges=SimpleQueue()
    timeline=[]
    measurements=[]
    original=pulse.u.NotifyWinEvent

    def notify(event,hwnd,object_id,child_id):
        if (event==0x800A and object_id==-4 and child_id==0
                and gui.GetClassName(hwnd)=="OpenDiveFullHDWatchFixture"):
            index,remainder=divmod(len(timeline),2)
            if index<len(pulse.PULSES):
                stamp=perf_counter_ns()
                phase="off" if remainder else "on"
                timeline.append({"tile_index":index,"phase":phase,"at_ns":stamp})
                edges.put((hwnd,index,phase,stamp))
        original(event,hwnd,object_id,child_id)

    sampler=Thread(target=sample,args=(edges,measurements,done))
    sampler.start()
    try:
        pulse.u.NotifyWinEvent=notify
        pulse.run(binary,continuous=True,sustained=True,check_events=True)
    finally:
        pulse.u.NotifyWinEvent=original
        done.set()
        sampler.join(timeout=10)
        assert not sampler.is_alive()
        with args.observations.open("x",encoding="utf-8",newline="\n") as output:
            json.dump({"producer_events":timeline,"desktop_pixel_sample_intervals":measurements,
                       "raw_frame_files_retained":0,"physical_panel_presentation_proven":False},output,indent=2)
            output.write("\n")


if __name__=="__main__":
    main()

