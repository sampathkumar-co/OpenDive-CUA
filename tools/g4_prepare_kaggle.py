"""Seal the same 200 public screenshots previously used for OCR.
No private screenshots or model calls. Dataset truth stays in the scoring manifest.
"""
import argparse,json,math,pathlib,tempfile,zipfile
from g4_screenspot import REV,SEED,manifest,download,image_index,load_image
from g4_benchmark import canonical,digest,load_sealed,validate_case
from PIL import Image

def convert(sample,im,root,i):
    ow,oh=im.size
    x,y,bw,bh=sample["bbox"]
    if not (0<=x<x+bw<=ow and 0<=y<y+bh<=oh):raise ValueError("invalid source box")
    ratio=min(1,4096/ow,4096/oh,math.sqrt(1920*1080/(ow*oh)))
    w,h=max(1,int(ow*ratio)),max(1,int(oh*ratio))
    if (w,h)!=(ow,oh):im=im.resize((w,h),Image.Resampling.LANCZOS)
    case_id=f"P{i:03d}"
    path=root/(case_id+".png");im.save(path,format="PNG")
    b=[math.floor(x*w/ow),math.floor(y*h/oh),math.ceil((x+bw)*w/ow),math.ceil((y+bh)*h/oh)]
    c={"id":case_id,"category":sample["split"]+"_"+sample["type"],"width":w,"height":h,
       "query":sample["instruction"],"expected_status":"target","target_box":b,"critical":False,
       "image_sha256":digest(path.read_bytes()),"source":"ScreenSpot-v2 "+REV+" "+sample["id"]}
    validate_case(c);return c

def main():
    p=argparse.ArgumentParser();p.add_argument("output",type=pathlib.Path);a=p.parse_args()
    a.output.mkdir(parents=True,exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="od-kaggle-public-") as td:
        root=pathlib.Path(td);selected=manifest(root);archive=root/"images.zip"
        download("screenspotv2_image.zip",archive,1_700_000_000)
        cases=[]
        with zipfile.ZipFile(archive) as z:
            index=image_index(z)
            for i,sample in enumerate(selected):cases.append(convert(sample,load_image(z,index,sample["image"]),a.output,i))
    m={"version":1,"split":"public_screenspot_v2","dataset_revision":REV,"seed":SEED,"cases":cases}
    (a.output/"manifest.json").write_bytes(canonical(m));seal=digest(canonical(m))
    (a.output/"seal.txt").write_text(seal+"\n",encoding="ascii")
    load_sealed(a.output,seal)
    print("G4_KAGGLE_PUBLIC_SEAL",seal,"CASES",len(cases),flush=True)
if __name__=="__main__":main()
