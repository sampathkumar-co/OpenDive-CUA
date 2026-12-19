"""Summarize real full-frame runs and review-only format or transport arms."""
from collections import defaultdict
import json
import math
import sys

from compare import read, summary

RATES={
    "claude-haiku-5-5":(.10,.50),
    "claude-haiku-4-5-20251001":(1,5),
}


def percentiles(samples):
    ordered=sorted(samples)
    return {f"p{percent}":ordered[math.ceil(len(ordered)*percent/100)-1] if ordered else None
            for percent in (50,95,99)}


def report(paths):
    groups=defaultdict(list)
    for path in paths:
        for row in read(path):
            if "case" in row:
                key=(row["task"],row["model"],row.get("mode","schema"))
                groups[key].append(row)
    for (task,model,mode),rows in groups.items():
        times=[row["perception_ms"] for row in rows if "perception_ms" in row]
        tokens=[r for r in rows if type(r.get("input_tokens")) is int and type(r.get("output_tokens")) is int]
        ttft=[row["ttft_visible_ms"] for row in rows if row.get("ttft_visible_ms") is not None]
        data={"task":task,"model":model,"mode":mode,
              **summary(rows),"perception_ms":percentiles(times),
              "api_ms":percentiles([r["api_ms"] for r in rows if "api_ms" in r]),
              "ttft_visible_ms":percentiles(ttft),"ttft_samples":len(ttft),"token_rows":len(tokens),
              "stream_delivered":sum(r.get("stream_delivered") is True for r in rows)}
        if model in RATES and len(tokens)==len(rows):
            price_in,price_out=RATES[model]
            # Haiku 5.5 has a higher tier on an individual prompt above 100K tokens.
            cost=sum(((r["input_tokens"]*price_in+r["output_tokens"]*price_out)*
                      (5 if model=="claude-haiku-5-5" and r["input_tokens"]>100_000 else 1))
                      for r in tokens)/1e6
            data.update(estimated_usd_for_sample=cost,
                        estimated_usd_per_hour_at_60_requests=cost*60/len(rows),
                        estimated_usd_per_hour_serial_saturation=cost*3_600_000/sum(times)
                        if len(times)==len(rows) and sum(times)>0 else None)
        print(json.dumps(data))


if __name__=="__main__":
    report(sys.argv[1:])
