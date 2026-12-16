"""Public-data-only CPU feasibility probe for the MIT OmniParser detector.
No private screenshots, no actions, no semantic grounding claims.
"""
import argparse, json, math, pathlib, tempfile, time, urllib.request, zipfile
from g4_screenspot import manifest, download, image_index, load_image, REV, hit
MODEL_REV="9db5ab1e17f2c5182bf0c019cb237127348f3d3b"
MODEL_URL="https://huggingface.co/microsoft/OmniParser-v2.0/resolve/"+MODEL_REV+"/icon_detect_v3/model.pt"
def model_download(path):
    count=0
    with urllib.request.urlopen(MODEL_URL,timeout=90) as src,path.open("wb") as dst:
        while b:=src.read(1024*1024):
            count+=len(b)
            if count>1_000_000_000:raise ValueError("detector weight budget")
            dst.write(b)
def detect(model,image):
    import torch, numpy as np
    from torchvision.ops import nms
    from PIL import Image
    # Same published head layout and top-left letterbox geometry, pinned
    # thresholds. This is detection, not interpretation of intent.
    side=1280;w,h=image.size;scale=min(side/w,side/h)
    resized=image.resize((max(1,round(w*scale)),max(1,round(h*scale))),Image.Resampling.BILINEAR)
    padded=Image.new("RGB",(side,side),(114,114,114));padded.paste(resized)
    inp=torch.from_numpy(np.asarray(padded).copy()).permute(2,0,1)[None].float()/255
    with torch.inference_mode():heads=model(inp)
    if len(heads)!=6:raise ValueError("unexpected published detector output")
    all_boxes=[];all_scores=[]
    for level,stride in enumerate((8,16,32)):
        score=heads[level*2][0,0].sigmoid()
        dist=heads[level*2+1][0]
        rows,cols=score.shape
        if tuple(dist.shape)!=(4,rows,cols):raise ValueError("unexpected detector head shape")
        ys,xs=torch.meshgrid(torch.arange(rows),torch.arange(cols),indexing="ij")
        xs=xs+0.5;ys=ys+0.5
        box=torch.stack((xs-dist[0],ys-dist[1],xs+dist[2],ys+dist[3]),dim=-1).reshape(-1,4)*stride/scale
        all_boxes.append(box);all_scores.append(score.flatten())
    boxes=torch.cat(all_boxes);scores=torch.cat(all_scores)
    valid=(scores>.35)&torch.isfinite(boxes).all(dim=1)&torch.isfinite(scores)
    boxes=boxes[valid];scores=scores[valid]
    boxes[:,0::2].clamp_(0,w);boxes[:,1::2].clamp_(0,h)
    valid=(boxes[:,2]>boxes[:,0])&(boxes[:,3]>boxes[:,1]);boxes=boxes[valid];scores=scores[valid]
    chosen=nms(boxes,scores,.45)[:256]
    return boxes[chosen].tolist()
def main():
    import torch
    ap=argparse.ArgumentParser();ap.add_argument("--out",type=pathlib.Path,required=True);args=ap.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    torch.set_num_threads(min(4,torch.get_num_threads()))
    with tempfile.TemporaryDirectory(prefix="g4-icon-public-") as td:
        folder=pathlib.Path(td)
        # First 20 icon tasks in the frozen selection, no outcome selection.
        tasks=[r for r in manifest(folder) if r["type"] in ("icon","icon/widget")][:20]
        if len(tasks)!=20:raise ValueError("frozen icon cohort unavailable")
        (args.out/"manifest.json").write_text(json.dumps({"dataset_revision":REV,"model_revision":MODEL_REV,"tasks":tasks},indent=2),encoding="utf-8")
        weights=folder/"detector.pt";model_download(weights)
        start=time.perf_counter_ns()
        model=torch.jit.load(str(weights),map_location="cpu").eval()
        load_us=(time.perf_counter_ns()-start)//1000
        archive=folder/"screens.zip";download("screenspotv2_image.zip",archive,1_700_000_000)
        rows=[]
        with zipfile.ZipFile(archive) as z,(args.out/"trials.jsonl").open("w",encoding="utf-8") as out:
            index=image_index(z)
            for r in tasks:
                row={"id":r["id"],"source":r["source"],"detected":False,"latency_us":None}
                try:
                    im=load_image(z,index,r["image"])
                    begin=time.perf_counter_ns();boxes=detect(model,im);row["latency_us"]=(time.perf_counter_ns()-begin)//1000
                    row["candidates"]=len(boxes)
                    # Oracle recall only, NOT instruction-conditioned accuracy.
                    row["detected"]=any(hit(((b[0]+b[2])/2,(b[1]+b[3])/2),r["bbox"]) for b in boxes)
                except Exception as e:row["error"]=repr(e)[:500]
                rows.append(row);out.write(json.dumps(row)+"\n");out.flush();print("G4_ICON_TRIAL",json.dumps(row),flush=True)
        timings=sorted(r["latency_us"] for r in rows if r["latency_us"] is not None)
        summary={"planned":20,"candidate_recall_count":sum(r["detected"] for r in rows),"cpu_p95_us":timings[math.ceil(.95*len(timings))-1] if timings else None,"successful_timings":len(timings),"model_load_us":load_us,"semantic_grounding_measured":False,"qualification":False,"model_revision":MODEL_REV}
        (args.out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8");print("G4_ICON_RESULT",json.dumps(summary),flush=True)
if __name__=="__main__":main()
