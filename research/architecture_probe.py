"""Independent Python reference probe. Not a Rust implementation test."""
import hashlib, json, pathlib, tempfile, time, statistics, platform
N=20000
BUDGET=1024*1024
MAX_COUNT=500
MAX_ENTRY=16384

def plan(intent):
    if intent == 'list': return {'version':1,'steps':[{'type':'list','path':'.'}]}
    if intent.startswith('exists '): return {'version':1,'steps':[{'type':'exists','path':intent[7:]}]}
    return None

def key(intent,scope):
    return hashlib.sha256(b'opendive/v1\0'+str(scope).encode()+b'\0'+intent.strip().encode()).hexdigest()+'.skill'

def store(root,scope,intent,p):
    if not all(a['type'] in ('list','exists') for a in p['steps']): return False
    b=json.dumps(p,separators=(',',':')).encode()
    if len(b)>MAX_ENTRY:return False
    dest=root/key(intent,scope)
    if dest.exists():return False
    entries=sorted(root.glob('*.skill'),key=lambda f:(f.stat().st_mtime_ns,f.name))
    size=sum(f.stat().st_size for f in entries)
    while size+len(b)>BUDGET or len(entries)>=MAX_COUNT:
        victim=entries.pop(0);size-=victim.stat().st_size;victim.unlink()
    with dest.open('xb') as f:f.write(b)
    return True

def recall(root,scope,intent):
    p=root/key(intent,scope)
    return json.loads(p.read_bytes()) if p.exists() else None

def measure(fn):
    for _ in range(500):fn()
    t=[]
    for _ in range(N):
        start=time.perf_counter_ns();fn();t.append(time.perf_counter_ns()-start)
    t.sort();return {'p50_ns':int(statistics.median(t)),'p95_ns':t[int(N*.95)]}

def main():
    with tempfile.TemporaryDirectory() as d:
        root=pathlib.Path(d);scope=root/'workspace';scope.mkdir();cache=root/'cache';cache.mkdir()
        p=plan('list');assert store(cache,scope,'list',p)
        assert recall(cache,scope,'list')==p
        assert recall(cache,root/'other','list') is None
        assert not store(cache,scope,'bad',{'version':1,'steps':[{'type':'create','path':'x','text':'secret'}]})
        assert not store(cache,scope,'huge',plan('exists '+'x'*17000))
        assert not store(cache,scope,'list',p)
        results={'direct_parse':measure(lambda:plan('list')),'disk_cache':measure(lambda:recall(cache,scope,'list'))}
        for i in range(1000):store(cache,scope,'exists '+str(i),plan('exists '+str(i)))
        entries=list(cache.glob('*.skill'));size=sum(x.stat().st_size for x in entries)
        assert len(entries)<=MAX_COUNT and size<=BUDGET
        assert recall(cache,scope,'exists 999')==plan('exists 999')
        assert recall(cache,scope,'exists 0') is None
        print(json.dumps({'runtime':platform.python_version(),'platform':platform.machine(),'iterations_per_route':N,'results':results,'cache_entries':len(entries),'cache_payload_bytes':size,'assertions_passed':9},indent=2))
if __name__=='__main__':main()
