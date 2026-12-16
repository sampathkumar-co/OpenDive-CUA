"""New predeclared synthetic stress set for unchanged G5 recognition/grounding.

Different names, domains, speakers, speech rates, positive and negative cases.
No tuning or model selection from the results. Not a human or blind holdout.
"""
import argparse,asyncio,hashlib,json,subprocess
from pathlib import Path
from compare_context_audio import benchmark,save
from diagnose_stt import kokoro_pcm,write_wav

# Inventories and requests are only evaluation data, never production rules.
DOMAINS=[
 ('Shipping Manifest','Shipment Manifest','csv','dispatch','eta.txt'),
 ('Orchestra Roster','Orchestra Roster Old','txt','scores','rehearsal.log'),
 ('Museum Catalog','Museum Catalog Draft','csv','exhibits','hours.txt'),
 ('Clinic Schedule','Clinic Schedules','txt','rooms','reminders.log'),
 ('Harvest Estimate','Harvest Estimates','csv','fields','rainfall.txt'),
 ('Server Status','Server Status Backup','log','archives','uptime.txt'),
 ('Flight Checklist','Flight Checklists','md','routes','crew.txt'),
 ('Camera Settings','Camera Setting','txt','captures','lens.csv'),
 ('Library Register','Library Registers','csv','shelves','opening.txt'),
 ('Workshop Manual','Workshop Manuals','txt','parts','tools.csv'),
 ('Volunteer List','Volunteer Lists','csv','events','contact.txt'),
 ('Energy Forecast','Energy Forecast Draft','txt','meters','usage.csv'),
]
def cases():
    rows=[]
    for i,(stem,distractor,ext,folder,other) in enumerate(DOMAINS):
        filename=f'{stem}.{ext}';spoken=f'{stem.lower()} dot {ext}'
        names=[filename,f'{distractor}.{ext}',folder,other]
        entries=[
            (f'could you read the file named {spoken}',[{'type':'read','path':filename}]),
            (f'what is inside the {folder} folder',[{'type':'list','path':folder}]),
            (f'is {other.replace("."," dot ")} present',[{'type':'exists','path':other}]),
            (f'do not read {spoken}',None),
            (f'read the missing document number {i+20}',None),
        ]
        # Introduce new semantic phrasing and a clear negation. Exact resolver
        # may abstain; that is a miss on positive requests, not a success.
        for j,(reference,steps) in enumerate(entries):
            for source in ('espeak_variant','kokoro_variant'):
                rows.append(dict(id=f'holdout-{len(rows):03d}',suite='positive' if steps else 'negative',
                    root_names=names,reference=reference,source=source,
                    voice=(['en-us','en-gb','en-sc'][i%3] if source=='espeak_variant'
                        else ['am_michael','bf_emma','af_bella'][i%3]),
                    rate=[145,165,185][(i+j)%3],
                    expected={'version':1,'steps':steps} if steps else None))
    return rows

async def generate(assets,folder,rows):
    from pipecat.services.kokoro.tts import KokoroTTSService
    from pipecat.transcriptions.language import Language
    folder.mkdir(exist_ok=False)
    for row in rows:
        if row['source']=='espeak_variant':
            raw_wave=subprocess.run(['espeak-ng','-v',row['voice'],'-s',str(row['rate']),'--stdout',row['reference']],
                stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True).stdout
            raw=subprocess.run(['ffmpeg','-v','error','-i','pipe:0','-f','s16le','-ac','1','-ar','16000','pipe:1'],
                input=raw_wave,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True).stdout
        else:
            tts=KokoroTTSService(model_path=str((assets/'kokoro-v1.0.onnx').resolve()),
                voices_path=str((assets/'voices-v1.0.bin').resolve()),
                settings=KokoroTTSService.Settings(voice=row['voice'],language=Language.EN))
            raw=await kokoro_pcm(tts,row['reference'])
        if not raw:raise RuntimeError('empty fixture')
        write_wav(folder/(row['id']+'.wav'),raw)
        row['sha256']=hashlib.sha256(raw).hexdigest()
    save(folder/'manifest.json',rows)

def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False)
    rows=cases()
    assert len(rows)==120 and len({r['id'] for r in rows})==120
    save(a.out/'predeclared-cases.json',rows)
    asyncio.run(generate(a.assets,a.out/'fixtures',rows))
    summary=benchmark(a.assets,a.out/'fixtures',a.out)
    save(a.out/'summary.json',summary)
    print('G5_NEW_STRESS '+json.dumps(summary),flush=True)
if __name__=='__main__':main()
