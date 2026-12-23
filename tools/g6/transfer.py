"""Production CLI transfer regression: synthetic filesystem only, no model calls.
Predeclare all input plans and variants before executing anything. Verify
actual observation hashes, deny, absent paths, scope, and retained cache bytes.
"""
import argparse,csv,hashlib,json,os,re,subprocess,tempfile,time
from pathlib import Path

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def write(path,x):path.write_text(json.dumps(x),encoding='utf8')
def hash_observation(x):return hashlib.sha256(json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()).hexdigest()
def run(exe,w,c,mode,ident,b,plan=None,answers=''):
    cmd=[str(exe),'skill','--trusted-workspace',mode,str(w),str(c),ident,str(b)]
    if plan is not None:cmd.append(str(plan))
    start=time.perf_counter()
    p=subprocess.run(cmd,input=answers,text=True,encoding='utf8',errors='replace',capture_output=True,timeout=45)
    rows=[json.loads(x) for x in p.stdout.splitlines() if x.strip()]
    return dict(exit=p.returncode,rows=rows,stderr=p.stderr,elapsed_ms=(time.perf_counter()-start)*1000)
def plan_steps(bindings,ops):
    return [{'type':k,'path':bindings[name]} for k,name in ops]
def verify(result,steps,root,learned):
    if result['exit'] or not result['rows']:return False
    rows=result['rows'];actions=[r for r in rows if 'step' in r]
    if rows[0].get('plan')!={'version':1,'steps':steps} or len(actions)!=len(steps):return False
    for i,(r,a) in enumerate(zip(actions,steps),1):
        p=root/a['path']
        expected={'entries':sorted(x.name for x in p.iterdir())} if a['type']=='list' else {'exists':p.exists()}
        if not r.get('ok') or r.get('step')!=i or r.get('observation_sha256')!=hash_observation(expected):return False
    return rows[-1].get('learned') is learned and rows[-1].get('model_calls')==0
def provision_windows_fixture(base,workspace):
    if os.name!='nt':return
    if os.environ.get('GITHUB_ACTIONS')!='true' or os.environ.get('OPENDIVE_DISPOSABLE_WINDOWS_G6')!='1':
        raise RuntimeError('explicit disposable CI authorization required')
    runner=Path(os.environ['RUNNER_TEMP']).resolve()
    base=base.resolve();workspace=workspace.resolve()
    if not base.is_relative_to(runner) or base==runner or workspace.parent!=base:
        raise ValueError('fixture ACL must be inside disposable runner temp')
    user=subprocess.check_output(['whoami.exe','/user','/fo','csv','/nh'],text=True)
    sid=list(csv.reader(user.splitlines()))[0][1].strip()
    if not re.fullmatch(r'S-1-(?:\d+-)*\d+',sid):raise ValueError('invalid runner SID')
    subprocess.run(['icacls.exe',str(base),'/grant','*'+sid+':RX'],check=True,capture_output=True,timeout=30)
    subprocess.run(['icacls.exe',str(workspace),'/grant','*'+sid+':(OI)(CI)RX','/T'],check=True,capture_output=True,timeout=60)
    print('G6_FIXTURE_ACL disposable_workspace_only=true',flush=True)
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    with tempfile.TemporaryDirectory(prefix='g6-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as tmp:
        base=Path(tmp);w=base/'workspace';c=base/'cache';other=base/'other';inputs=base/'inputs'
        for d in (w,c,other,inputs):d.mkdir()
        # 100 distinct identities and varying 2–5-step structures. This is
        # controlled structural transfer, not autonomous discovery or 100 apps.
        cases=[]
        for i in range(100):
            train={'directory':f'train-{i:03d}','document':f'train-{i:03d}/a.txt'}
            new={'directory':f'variant-{i:03d}','document':f'variant-{i:03d}/b.txt'}
            ops=[('list','directory'),('exists','document')]
            if i%2:ops.reverse()
            if i%3==0:ops.append(('exists','directory'))
            if i%5==0:ops.append(('list','directory'))
            cases.append(dict(id=f'workflow-{i:03d}',training=train,variant=new,ops=ops))
        write(a.out/'frozen-cases.json',cases)
        for case in cases:
            for field in ('training','variant'):
                b=case[field];(w/b['directory']).mkdir()
                (w/b['document']).write_text('RAW_OBSERVATION_SECRET_MARKER',encoding='utf8')
        provision_windows_fixture(base,w)
        successes=[];train_success=[];logs=a.out/'trials.jsonl'
        for case in cases:
            name=case['id'];ops=case['ops']
            t=inputs/'train.json';v=inputs/'variant.json';f=inputs/'plan.json'
            write(t,case['training']);write(v,case['variant'])
            steps=plan_steps(case['training'],ops);write(f,{'version':1,'steps':steps})
            tr=run(exe,w,c,'train',name,t,f,'y\n'*(2+len(steps)))
            train_ok=verify(tr,steps,w,True);train_success.append(train_ok)
            expected=plan_steps(case['variant'],ops)
            replay=run(exe,w,c,'replay',name,v,answers='y\n'*(1+len(expected)))
            replay_ok=verify(replay,expected,w,False);successes.append(replay_ok)
            with logs.open('a',encoding='utf8') as out:print(json.dumps(dict(id=name,train_ok=train_ok,replay_ok=replay_ok,train=tr,replay=replay)),file=out)
        first=cases[0];b=inputs/'control.json';write(b,first['variant'])
        denied=run(exe,w,c,'replay',first['id'],b,answers='y\nn\n')
        cross=run(exe,other,c,'replay',first['id'],b,answers='y\n')
        write(b,{'directory':'../outside','document':'a.txt'})
        unsafe=run(exe,w,c,'replay',first['id'],b,answers='y\n')
        write(b,{'directory':'missing','document':'missing/a.txt'})
        missing=run(exe,w,c,'replay',first['id'],b,answers='y\n'*8)
        controls={'denied_no_action':denied['exit']!=0 and not any('step' in r for r in denied['rows']),
            'cross_scope_no_action':cross['exit']!=0 and not any('step' in r for r in cross['rows']),
            'unsafe_binding_no_action':unsafe['exit']!=0 and not any('step' in r for r in unsafe['rows']),
            'missing_no_false_success':missing['exit']!=0 and not any(r.get('ok') is True for r in missing['rows'])}
        files=list(c.glob('*.skill'));data=b''.join(f.read_bytes() for f in files)
        privacy={'no_training_paths':all(b'train-' not in f.read_bytes() for f in files),
            'no_variant_paths':b'variant-' not in data,'no_observation_marker':b'RAW_OBSERVATION_SECRET_MARKER' not in data,
            'no_leftover_lock':not (c/'writer.lock').exists()}
        alloc=None
        if os.name=='posix':alloc=sum(x.stat().st_blocks*512 for x in [c,*c.iterdir()])
        summary=dict(scope='explicit parameterized filesystem workflows only',
            training_pass=sum(train_success),training_n=len(cases),transfer_pass=sum(successes),transfer_n=len(cases),
            controls=controls,privacy=privacy,cache_records=len(files),payload_bytes=len(data),allocated_tree_bytes_unix=alloc,
            model_call_reduction_pct=None,warm_speedup_median=None)
        write(a.out/'summary.json',summary);print('G6_TRANSFER '+json.dumps(summary),flush=True)
        if not all(train_success+successes) or not all(controls.values()) or not all(privacy.values()):raise SystemExit(1)
if __name__=='__main__':main()
