"""Frozen development holdout v1: official ScreenSpot-v2 desktop/web.
One instruction per distinct screenshot, no cherry-picking. Public images
only. The deterministic OCR baseline is not a full semantic GUI agent.
"""
import argparse, collections, hashlib, io, json, math, pathlib, queue, re, struct, subprocess, tempfile, threading, time, urllib.request, zipfile
from PIL import Image
REV="5efbb1f1b5463a575f2eb7bc30fe29e49c15f93c"
BASE="https://huggingface.co/datasets/OS-Copilot/ScreenSpot-v2/resolve/"+REV+"/"
SEED="opendive-g4-screenspot-v1-20261216"
def rank(s):return hashlib.sha256((SEED+"|"+s).encode()).hexdigest()
def download(name,path,limit):
    total=0
    with urllib.request.urlopen(BASE+name,timeout=90) as r,open(path,"wb") as out:
        while True:
            block=r.read(1024*1024)
            if not block:break
            total+=len(block)
            if total>limit:raise ValueError("download budget exceeded")
            out.write(block)
    return total
def manifest(folder):
    rows=[]
    for split in ("desktop","web"):
        name=f"screenspot_{split}_v2.json";path=folder/name
        download(name,path,2_000_000)
        for i,r in enumerate(json.loads(path.read_text(encoding="utf-8"))):
            # Original official annotations are pixel xywh.
            image=r["img_filename"]
            rows.append({"id":f"{split}:{i}","split":split,"image":image,"instruction":r["instruction"],"type":r["data_type"],"source":r["data_source"],"bbox":r["bbox"]})
    # Choose one task per image independent of its answer or model output.
    rows.sort(key=lambda r:rank(r["image"]+"|"+r["id"]))
    distinct={}
    for row in rows:distinct.setdefault(row["image"],row)
    groups=collections.defaultdict(list)
    for row in distinct.values():groups[(row["split"],row["type"])].append(row)
    for group in groups.values():group.sort(key=lambda r:rank(r["image"]))
    # Fixed round-robin across available desktop/web and text/icon groups.
    chosen=[]
    while len(chosen)<200:
        progress=False
        for key in sorted(groups):
            if groups[key] and len(chosen)<200:
                chosen.append(groups[key].pop(0));progress=True
        if not progress:raise RuntimeError("fewer than 200 distinct eligible screenshots")
    assert len({r["image"] for r in chosen})==200
    return chosen
def image_index(z):
    result={}
    for p in z.infolist():
        if p.is_dir():continue
        name=pathlib.PurePosixPath(p.filename).name
        if not name.lower().endswith((".jpg",".jpeg",".png",".webp")):continue
        if name in result:raise ValueError("duplicate archive image basename")
        result[name]=p
    return result
def load_image(z,index,name):
    entry=index[name]
    if entry.file_size>32_000_000:raise ValueError("image compressed-file budget")
    with Image.open(io.BytesIO(z.read(entry))) as im:
        if im.width*im.height>32_000_000:raise ValueError("image size budget")
        return im.convert("RGB")
def query(text):
    # Frozen, generic lexical rule; no target type or bounding box is used.
    quoted=re.findall(r"""["“]([^"”]{1,256})["”]|'([^']{1,256})'""",text)
    if len(quoted)==1:return next(x for x in quoted[0] if x)
    if len(quoted)>1:return ""
    return re.sub(r"^(?:click|tap|select|choose|press|open)\s+(?:on\s+)?(?:the\s+)?","",text.strip(),count=1,flags=re.I).strip().rstrip(".")
def ground(words,q,w,h):
    # Mirror production exact phrase/adjacency matcher. No fuzzy or semantic
    # guess. A duplicate always abstains; truncated words fail the trial.
    tokens=q.split()
    if not (1<=len(tokens)<=8 and 0<len(q.encode())<=256):return None,"unsupported_query"
    lines=collections.defaultdict(list)
    for line,t,x,y,bw,bh in words:
        text=bytes.fromhex(t).decode("utf-8")
        if not text or len(text.encode())>256 or len(text.split())!=1 or any(ord(c)<32 for c in text):return None,"invalid_word"
        if not (0<=x<x+bw<=w and 0<=y<y+bh<=h):return None,"invalid_box"
        lines[line].append((text,x,y,bw,bh))
    candidates=[]
    for line in lines.values():
        for i in range(len(line)-len(tokens)+1):
            span=line[i:i+len(tokens)]
            if [p[0] for p in span]!=tokens:continue
            valid=True
            for a,b in zip(span,span[1:]):
                overlap=max(0,min(a[2]+a[4],b[2]+b[4])-max(a[2],b[2]))
                if b[1]<a[1] or max(0,b[1]-a[1]-a[3])>max(a[4],b[4]) or overlap*2<min(a[4],b[4]):valid=False
            if not valid:continue
            left=min(p[1] for p in span);top=min(p[2] for p in span)
            right=max(p[1]+p[3] for p in span);bottom=max(p[2]+p[4] for p in span)
            candidates.append(((left+right)/2,(top+bottom)/2))
    return (candidates[0],"unique") if len(candidates)==1 else (None,"ambiguous" if candidates else "not_found")
class OCR:
    def __init__(self,exe):self.exe=exe;self.p=None
    def close(self):
        if self.p:
            self.p.kill() if self.p.poll() is None else None
            self.p.wait(timeout=5);self.p=None
    def run(self,im):
        if self.p is None:
            self.p=subprocess.Popen([self.exe],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=None)
        # bounded read/write as one transaction, killed on timeout.
        q=queue.Queue();p=self.p
        def transact():
            try:
                payload=struct.pack("<II",im.width,im.height)+im.convert("RGBA").tobytes("raw","BGRA")
                p.stdin.write(payload);p.stdin.flush()
                result=p.stdout.readline(512*1024)
                if not result.endswith(b"\n"):raise RuntimeError("missing or oversized OCR reply")
                q.put((True,json.loads(result)))
            except Exception as e:q.put((False,repr(e)))
        threading.Thread(target=transact,daemon=True).start()
        try:ok,val=q.get(timeout=20)
        except queue.Empty:self.close();raise TimeoutError("OCR deadline")
        if not ok:self.close();raise RuntimeError(val)
        return val
def hit(point,bbox):
    x,y,w,h=bbox
    return point is not None and x<=point[0]<=x+w and y<=point[1]<=y+h
def summarize(rows):
    groups={}
    for key in ["all"]+sorted({r["split"]+"_"+r["type"] for r in rows}):
        subset=[r for r in rows if key=="all" or r["split"]+"_"+r["type"]==key]
        p=sorted(r["perception_us"] for r in subset if r.get("perception_us") is not None)
        groups[key]={"planned":len(subset),"correct":sum(r.get("correct",False) for r in subset),"abstained":sum(r.get("point") is None for r in subset),"perception_p95_us_successful_ocr_only":p[math.ceil(.95*len(p))-1] if p else None}
    return groups
def main():
    ap=argparse.ArgumentParser();ap.add_argument("--ocr",required=True);ap.add_argument("--out",type=pathlib.Path,required=True);args=ap.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="g4-public-holdout-") as temp:
        folder=pathlib.Path(temp);selected=manifest(folder)
        (args.out/"manifest.json").write_text(json.dumps({"dataset_revision":REV,"seed":SEED,"rows":selected},indent=2),encoding="utf-8")
        archive=folder/"screens.zip";download("screenspotv2_image.zip",archive,1_700_000_000)
        ocr=OCR(str(pathlib.Path(args.ocr).resolve()));rows=[]
        try:
            with zipfile.ZipFile(archive) as z:
                index=image_index(z)
                with (args.out/"trials.jsonl").open("w",encoding="utf-8") as log:
                    for sample in selected:
                        row={k:sample[k] for k in ("id","image","split","type","source")}
                        row.update(point=None,correct=False,perception_us=None)
                        start=time.perf_counter_ns()
                        try:
                            original=load_image(z,index,sample["image"])
                            ow,oh=original.size
                            ratio=min(1,4096/ow,4096/oh,math.sqrt(1920*1080/(ow*oh)))
                            im=original.resize((max(1,int(ow*ratio)),max(1,int(oh*ratio))),Image.Resampling.LANCZOS) if ratio<1 else original
                            result=ocr.run(im)
                            row["perception_us"]=result.get("perception_us")
                            if result["ok"]:
                                pred,status=ground(result["words"],query(sample["instruction"]),im.width,im.height)
                                row["status"]=status
                                if pred is not None:row["point"]=[pred[0]*ow/im.width,pred[1]*oh/im.height]
                            else:row["status"]=result["reason"]
                            # Truth accessed only for scoring, never passed to predictor.
                            row["correct"]=hit(row["point"],sample["bbox"])
                        except Exception as e:row["status"]="error";row["error"]=repr(e)[:500]
                        row["end_to_end_us"]=(time.perf_counter_ns()-start)//1000
                        rows.append(row);log.write(json.dumps(row)+"\n");log.flush()
                        print("G4_HOLDOUT_TRIAL",json.dumps(row),flush=True)
        finally:ocr.close()
        summary={"dataset_revision":REV,"distinct_screens":len({r["image"] for r in rows}),"groups":summarize(rows),"route":"OCR literal phrase baseline, not a full agent","qualification":False,"critical_dynamic_changes_measured":False,"raw_screenshots_in_artifact":0}
        (args.out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8");print("G4_HOLDOUT_RESULT",json.dumps(summary),flush=True)
        assert len(rows)==200
if __name__=="__main__":main()
