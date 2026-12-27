"""Attribute transient evidence without inferring compositor presentation."""
import json
from pathlib import Path
import sys

PREFIX="G4_FULLHD_DEVELOPMENT "

def analyze(row):
    results=[]
    for pulse in row["pulse_trials"]:
        if pulse["produced_edges"] != 2:
            kind="producer_oracle_incomplete"
        elif pulse["observed_edges"]==2:
            kind="both_edges_observed"
        elif pulse["observed_edges"]>2:
            kind="extra_tile_edges"
        elif pulse.get("wgc_timestamps_in_producer_interval")==0:
            kind="no_capture_timestamp_in_interval"
        elif pulse.get("wgc_timestamps_in_producer_interval",0)>0:
            kind="capture_timestamp_without_expected_edges"
        else:
            kind="insufficient_timestamp_evidence"
        results.append({"tile":pulse["tile"],"classification":kind,
                        "presented_pixels_proven":False,**pulse})
    return {"capture_fps":row["capture_fps"],"event_channel":row.get("event_oracle"),
        "state_notifications_produced":row.get("state_notifications_produced"),
        "state_event_hints":row.get("state_event_hints"),"misses":row["incomplete_pulses"],
        "gdi_flush":row.get("producer_gdi_flush",False),"pulses":results}

if __name__=="__main__":
    for name in sys.argv[1:]:
        path=Path(name)
        for line in path.read_text("utf-8-sig").splitlines():
            if line.startswith(PREFIX):
                print(json.dumps({"run":path.name,**analyze(json.loads(line[len(PREFIX):]))}))
                break
        else:
            print(json.dumps({"run":path.name,"status":"no_capture_evidence"}))
