"""Attended local acoustic-path and reset probe. Never retains or uploads PCM."""
from argparse import ArgumentParser
from array import array
import hashlib
import json
import math
from pathlib import Path
import time

from voice_audio import PcmDevice, WasapiAecCapture
from voice_live import INPUT_RATE, OUTPUT_RATE


TONE_HZ = 1250


def tone(seconds):
    return array("h",(round(5200 * math.sin(math.tau*TONE_HZ*i/OUTPUT_RATE) *
                            min(1,i/120)) for i in range(round(OUTPUT_RATE*seconds)))).tobytes()


def tone_rms(frame):
    samples=array("h",frame)
    if not samples:
        return 0
    cosine=sum(v*math.cos(math.tau*TONE_HZ*i/INPUT_RATE) for i,v in enumerate(samples))
    sine=sum(v*math.sin(math.tau*TONE_HZ*i/INPUT_RATE) for i,v in enumerate(samples))
    return math.sqrt(2)*math.hypot(cosine,sine)/len(samples)


def measure(binary, use_aec):
    mic=WasapiAecCapture(binary) if use_aec else PcmDevice(True)
    try:
        output=PcmDevice(False)
        try:
            def sample_until(end):
                levels=[]
                while time.perf_counter()<end:
                    for frame in mic.read():
                        levels.append((time.perf_counter(),tone_rms(frame)))
                    time.sleep(.004)
                return levels

            baseline=sample_until(time.perf_counter()+.6)
            noise=sorted(level for _,level in baseline)
            if len(noise)<10:
                raise RuntimeError("microphone did not deliver enough physical baseline frames")
            floor=noise[math.ceil(len(noise)*.95)-1]
            threshold=max(45, 5*floor)
            started=time.perf_counter()
            output.write(tone(.55))
            before_reset=sample_until(started+.31)
            reset_started=time.perf_counter()
            output.clear()
            reset_done=time.perf_counter()
            tail=sample_until(reset_done+.45)
            above=[stamp for stamp,value in before_reset+tail if value>=threshold]
            return {"aec_requested":use_aec,"noise_tone_rms_p95":round(floor,3),
                    "acoustic_peak_tone_rms":round(max((r for _,r in before_reset+tail),default=0),3),
                    "speaker_to_microphone_detect_ms":round((above[0]-started)*1000,3) if above else None,
                    "last_detected_after_reset_ms":round(max(0,above[-1]-reset_started)*1000,3) if above else None,
                    "reset_api_elapsed_ms":round((reset_done-reset_started)*1000,3),
                    "mic_frames":len(baseline)+len(before_reset)+len(tail)}
        finally:
            output.close()
    finally:
        mic.close()


def main():
    ap=ArgumentParser()
    ap.add_argument("--binary",type=Path,required=True)
    ap.add_argument("--output",type=Path,required=True)
    ap.add_argument("--aec",action="store_true")
    args=ap.parse_args()
    print("This local test plays a brief tone and records its pickup through the physical microphone.")
    print("Keep an ordinary speaker volume. No microphone samples are saved or sent.")
    if input("Type ATTEND to consent to this local audio test: ").strip()!="ATTEND":
        return 2
    binary=args.binary.resolve(strict=True)
    evidence={"binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
              "raw_audio_retained":False,"remote_transmissions":0,"qualification":False,"trials":[]}
    with args.output.open("x",encoding="utf-8") as report:
        try:
            for use_aec in ((False,True) if args.aec else (False,)):
                for _ in range(3):
                    try:
                        evidence["trials"].append(measure(binary,use_aec))
                    except Exception as error:
                        evidence["trials"].append({"aec_requested":use_aec,"error":str(error)})
                        break
                    time.sleep(.35)
        finally:
            json.dump(evidence,report,indent=2)
            report.write("\n")
    print(json.dumps(evidence,indent=2))
    return 0 if any(row.get("speaker_to_microphone_detect_ms") is not None for row in evidence["trials"]) else 1


if __name__=="__main__":
    raise SystemExit(main())
