"""Freeze a nested 10/30-task offline pilot from official metadata only."""
import hashlib,json,subprocess,sys
from pathlib import Path
RELEASE_COMMIT='3d778a3c9a34a079316f70df023b166700445792'
SEED='opendive-osworld-v21-offline-pilot-v1'
root=Path(sys.argv[1]).resolve()
git=lambda *a:subprocess.check_output(['git','-C',str(root),*a])
assert git('rev-parse','HEAD').decode().strip()==RELEASE_COMMIT
def read(path):
    data=git('show',f'{RELEASE_COMMIT}:{path}')
    return json.loads(data),hashlib.sha256(data).hexdigest()
manifest,mhash=read('benchmark_releases/osworld-v2.1.task_hashes.json')
pool,phash=read('evaluation_examples/test_v2_offline_no_internet.json')
ids=set(pool['tasks'])
official={x.removeprefix('task_').removesuffix('.py') for x in manifest['files']}
assert ids<=official and len(ids)==len(pool['tasks']) and len(ids)>=30
rank=lambda x:hashlib.sha256(f'{SEED}:{x}'.encode()).hexdigest()
selected=sorted(ids,key=rank)[:30]
print(json.dumps(dict(release_commit=RELEASE_COMMIT,seed=SEED,offline_pool_count=len(ids),
     official_task_manifest_sha256=mhash,offline_pool_json_sha256=phash,
     pilot=selected[:10],expansion=selected,category_coverage='unverified; audit before any 30-task diversity claim',
     replacement_policy='none; preserve failures and timeouts; no full-benchmark claim'),indent=2))
