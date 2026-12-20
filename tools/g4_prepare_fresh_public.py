"""Prepare eight disjoint public Windows screens at the existing pilot dataset revision."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil

from huggingface_hub import HfApi, hf_hub_download
from PIL import Image


def rank(value):
    return hashlib.sha256(("opendive-g4-disjoint-development-20261220|"+value).encode()).hexdigest()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pilot_manifest",type=Path)
    parser.add_argument("output",type=Path)
    args=parser.parse_args()
    pilot=json.loads(args.pilot_manifest.read_text(encoding="utf-8"))
    args.output.mkdir()
    repo,rev=pilot["source"],pilot["revision"]
    api=HfApi()
    files=api.list_repo_files(repo,repo_type="dataset",revision=rev)
    annotations=sorted((p for p in files if p.startswith("annotations/") and p.endswith("_windows.json")),key=rank)
    seen_images={c["img_filename"] for c in pilot["cases"]}
    seen_hashes={c["sha256"] for c in pilot["cases"]}
    picked=[]
    for path in annotations:
        kind="text" if len(picked)%2==0 else "icon"
        data=hf_hub_download(repo,path,repo_type="dataset",revision=rev)
        rows=json.loads(Path(data).read_text(encoding="utf-8"))
        for row in sorted(rows,key=lambda case:rank(case["id"])):
            if row["ui_type"]!=kind or row["img_filename"] in seen_images or row["platform"]!="windows":
                continue
            # Exclude source annotations that extend outside the source image.
            w,h=row["img_size"]
            l,t,r,b=row["bbox"]
            if not (0<=l<r<=w and 0<=t<b<=h):
                continue
            name=row["id"]+".png"
            path=hf_hub_download(repo,"images/"+row["img_filename"],repo_type="dataset",revision=rev)
            file=Path(path)
            sha=hashlib.sha256(file.read_bytes()).hexdigest()
            if sha in seen_hashes:
                continue
            with Image.open(file) as image:
                if list(image.size)!=row["img_size"]:
                    raise ValueError("image size mismatch")
            if file.stat().st_size>8_000_000:
                continue
            shutil.copyfile(file,args.output/name)
            picked.append({**row,"sha256":sha,"image_file":name})
            seen_hashes.add(sha)
            seen_images.add(row["img_filename"])
            print(row["id"],kind,file.stat().st_size,flush=True)
            break
        if len(picked)==8:
            break
    if len(picked)!=8:
        raise ValueError("insufficient distinct eligible images")
    manifest={"source":repo,"revision":rev,"seed":20261220,"selection":"ranked disjoint Windows applications",
              "cases":picked}
    (args.output/"manifest.json").write_text(json.dumps(manifest,indent=2)+"\n",encoding="utf-8",newline="\n")


if __name__=="__main__":
    main()
