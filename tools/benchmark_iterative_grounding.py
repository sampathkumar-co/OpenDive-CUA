"""Test a model-requested bounded crop using a separate, host-bound review."""
import argparse
import json
import os
from pathlib import Path

from benchmark_bound_grounding import encode_observation, overlap
from benchmark_free_grounding import DIRECT, DIRECT_SCHEMA, LIVE, STANDALONE, live_call, pilot_cases, projected, standalone_call
from benchmark_live_candidate_replay import PUBLIC_CASES


def inspect(raw, size):
    if not raw["bound"]:
        return None
    try:
        return projected(raw["raw"],size)
    except ValueError as error:
        raw["validation_error"]=str(error)
        return None


def quota_stop(audit):
    return "429" in audit.get("error","") or audit.get("provider_close_code") in (1008,1013)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model",choices=sorted(LIVE|STANDALONE))
    parser.add_argument("directory",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=parser.parse_args()
    key=os.environ["GEMINI_API_KEY"]
    call=live_call if args.model in LIVE else standalone_call
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        for ident,query,image,expected,reference,source in pilot_cases(args.directory):
            if ident not in PUBLIC_CASES:
                continue
            first=call(key,args.model,encode_observation(image),f"Find {query}.",DIRECT_SCHEMA,
                       DIRECT+" For this first call, a target box requests a tighter crop for a second review. "
                       "It need only surround the likely target with enough context to recognize it.")
            request=inspect(first,image.size)
            native_box=None
            crop_bounds=None
            second=None
            if request and request["status"]=="target":
                left,top,right,bottom=request["box"]
                # A model request cannot change the image source or trigger a new capture.
                # Limit expansion to the original immutable image and make at most one crop.
                pad_x=max(12,(right-left)*.25)
                pad_y=max(12,(bottom-top)*.25)
                bounds=(max(0,int(left-pad_x)),max(0,int(top-pad_y)),
                        min(image.width,int(right+pad_x+1)),min(image.height,int(bottom+pad_y+1)))
                width,height=bounds[2]-bounds[0],bounds[3]-bounds[1]
                if width>=18 and height>=18 and width*height<=image.width*image.height*.60:
                    crop_bounds=bounds
                    crop=image.crop(bounds)
                    scale=min(2,840/max(crop.size))
                    if scale>1:
                        from PIL import Image
                        crop=crop.resize((int(crop.width*scale),int(crop.height*scale)),Image.Resampling.LANCZOS)
                    second=call(key,args.model,encode_observation(crop),f"Find {query} in this crop.",DIRECT_SCHEMA,DIRECT)
                    proposal=inspect(second,crop.size)
                    if proposal and proposal["status"]=="target":
                        native_box=[(bounds[1]+value*height/crop.height if i%2 else bounds[0]+value*width/crop.width)
                                    for i,value in enumerate(proposal["box"])]
            center=bool(native_box and reference[0]<=(native_box[0]+native_box[2])/2<=reference[2] and
                        reference[1]<=(native_box[1]+native_box[3])/2<=reference[3])
            record={"case":ident,"model":args.model,"source":source,"target_box":reference,"crop_bounds":crop_bounds,
                    "proposal":native_box,"correct":center,"iou":overlap(reference,native_box) if native_box else None,
                    "first":first,"second":second,"review_only":True}
            stream.write(json.dumps(record)+"\n")
            stream.flush()
            print(ident,center,"crop" if crop_bounds else "no crop",flush=True)
            if quota_stop(first) or (second and quota_stop(second)):
                return


if __name__=="__main__":
    main()
