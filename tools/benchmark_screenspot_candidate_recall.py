import sys,json,hashlib,math,time,subprocess
from pathlib import Path
from PIL import Image
root=Path(__file__).resolve().parents[1];sys.path.insert(0,str(root/'tools'))
from benchmark_bound_grounding import inventory,encode_observation,overlap,extents
import argparse
ap=argparse.ArgumentParser()
ap.add_argument('pilot_directory',type=Path)
ap.add_argument('binary',type=Path)
ap.add_argument('--budget-fit',action='store_true')
args=ap.parse_args()
d=args.pilot_directory;m=json.loads((d/'hosted-data/manifest.json').read_text(encoding='utf-8-sig'));b=args.binary
print('BINARY_SHA256',hashlib.sha256(b.read_bytes()).hexdigest(),flush=True)
rows=[];output=d/(('candidate-recall-budget-fit-' if args.budget_fit else 'candidate-recall-current-')+str(time.time_ns())+'.jsonl')
with output.open('x',encoding='utf-8') as out:
 for s in m['cases']:
  p=d/'hosted-data'/s['image_file'];img=Image.open(p).convert('RGB');assert list(img.size)==s['img_size'];assert hashlib.sha256(p.read_bytes()).hexdigest()==s['sha256']
  w,h=img.size;f=min(1,math.sqrt(1920*1080/(w*h)));nw,nh=int(w*f),int(h*f);img=img if f==1 else img.resize((nw,nh),Image.Resampling.LANCZOS)
  while args.budget_fit and len(encode_observation(img))>320000:
   nw,nh=max(1,int(nw*.8)),max(1,int(nh*.8));img=Image.open(p).convert('RGB').resize((nw,nh),Image.Resampling.LANCZOS)
  t=[v*(nw/w if i%2==0 else nh/h) for i,v in enumerate(s['bbox'])];r={'id':s['id'],'type':s['ui_type'],'orig':[w,h],'tested':[nw,nh],'resized':(w,h)!=(nw,nh),'target':t}
  try:
   z=inventory(b,encode_observation(img),img.size);boxes=[extents(c['region']) for c in z['candidates']];r.update(n=len(boxes),iou=max((overlap(t,q) for q in boxes),default=0),center=any(t[0]<=(q[0]+q[2])/2<=t[2] and t[1]<=(q[1]+q[3])/2<=t[3] for q in boxes),ms=z['collector_ms'],boxes=boxes)
  except subprocess.CalledProcessError as e:r['error']=(e.stderr or str(e))[:500]
  except Exception as e:r['error']=str(e)[:500]
  rows.append(r);out.write(json.dumps(r)+'\n');out.flush();print(r['id'],r.get('n'),r.get('iou'),r.get('error',''),flush=True)
print('OUTPUT',output,flush=True)
for k in ['all','text','icon']:
 rr=[r for r in rows if k=='all' or r['type']==k];ts=sorted(r['ms'] for r in rr if 'ms'in r)
 print(json.dumps({'kind':k,'total':len(rr),'errors':sum('error'in r for r in rr),'resized':sum(r['resized'] for r in rr),'iou_ge_05':sum(r.get('iou',0)>=.5 for r in rr),'candidate_center_hit':sum(r.get('center',False) for r in rr),'p95_ms':ts[math.ceil(len(ts)*.95)-1] if ts else None}),flush=True)
