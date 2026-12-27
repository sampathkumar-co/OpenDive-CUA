import json, pathlib, time, math, re, hashlib
import kaggle_benchmarks as kbench
from kaggle_benchmarks.content_types import images

@kbench.task(name="opendive_screenspot_pro_windows_pilot")
def evaluate(llm) -> float:
    roots=list(pathlib.Path('/kaggle/input').rglob('manifest.json'))
    roots=[r for r in roots if json.loads(r.read_text()).get('source')=='likaixin/ScreenSpot-Pro']
    if len(roots)!=1: raise RuntimeError('Expected single Screenspot manifest')
    path=roots[0]
    manifest=json.loads(path.read_text())
    results=[]
    for case in manifest['cases']:
        p=path.parent/case['image_file']
        if hashlib.sha256(p.read_bytes()).hexdigest()!=case['sha256']:raise RuntimeError('Image hash mismatch')
        t=time.perf_counter()
        rec={'id':case['id'],'group':case['group'],'ui_type':case['ui_type'],'correct':False}
        try:
            with kbench.chats.new(case['id']):
                raw=llm.prompt('Locate the requested UI control in this screenshot. Return only a JSON array of two coordinates [x,y] normalized to 0..1000 relative to the entire image. If the element cannot be located return null. Requested control: '+case['instruction'],image=images.from_path(str(p)))
            rec['ms']=(time.perf_counter()-t)*1000
            rec['raw']=str(raw)
            try: point=json.loads(raw)
            except Exception: point=None
            # Keep strict and fence-stripped accuracy separate.
            if point is None and isinstance(raw,str):
                m=re.fullmatch(r'\s*```(?:json)?\s*(.*?)\s*```\s*',raw,re.S|re.I)
                if m:
                    try: point=json.loads(m.group(1));rec['fenced']=True
                    except Exception:pass
            if isinstance(point,list) and len(point)==2 and all(type(n) in (float,int) and math.isfinite(n) and 0<=n<=1000 for n in point):
                x,y=point[0]*case['img_size'][0]/1000,point[1]*case['img_size'][1]/1000
                x1,y1,x2,y2=case['bbox'];rec['point']=point
                rec['center_hit']=x1<=x<=x2 and y1<=y<=y2
                rec['correct']=rec['center_hit'] and not rec.get('fenced',False)
        except Exception as e:
            rec['error']=type(e).__name__;rec['ms']=(time.perf_counter()-t)*1000
        results.append(rec)
        print('SCREENSPOT_CASE',json.dumps(rec),flush=True)
    def stats(rows):
        timings=sorted(r['ms'] for r in rows)
        return {'n':len(rows),'strict':sum(r['correct'] for r in rows),'point_hit':sum(r.get('center_hit',False) for r in rows),'errors':sum('error' in r for r in rows),'p95_ms':timings[math.ceil(.95*len(rows))-1] if timings else None}
    print('SCREENSPOT_RESULT',json.dumps({'dataset_revision':manifest['revision'],'seed':manifest['seed'],'overall':stats(results),'by_type':{k:stats([r for r in results if r['ui_type']==k]) for k in ['text','icon']}}),flush=True)
    return sum(r['correct'] for r in results)/len(results)

# %%
evaluate.run(kbench.llm)
