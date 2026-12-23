"""Actual model-enabled broker, denial before external request. No secrets."""
import argparse,json,os,subprocess,tempfile
from pathlib import Path
from transfer import provision_windows_fixture

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
def main():
    p=argparse.ArgumentParser();p.add_argument('exe',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    a.out.mkdir(exist_ok=False,parents=True);exe=a.exe.resolve()
    with tempfile.TemporaryDirectory(prefix='g6-model-deny-',dir=os.environ.get('RUNNER_TEMP') if os.name=='nt' else None) as td:
        root=Path(td);w=root/'workspace';c=root/'cache';w.mkdir();c.mkdir()
        (w/'reports').mkdir();provision_windows_fixture(root,w)
        f=root/'req.json';f.write_text(json.dumps({'kind':'natural','intent':'List the reports directory','use_skills':True}))
        env=os.environ.copy();env.pop('OPENDIVE_API_KEY',None);env.pop('OPENDIVE_MODEL',None)
        cmd=[str(exe),'skill','--trusted-workspace','agent',str(w),str(c),str(f),'--cloud']
        result=subprocess.run(cmd,input='y\ny\nn\n',text=True,capture_output=True,env=env,timeout=30)
        summary={'exit':result.returncode,'denied':result.returncode!=0 and 'model consent denied' in result.stderr,
            'no_model_attempt':not result.stdout.strip(),'no_learned_records':not list(c.glob('*.skill'))}
        (a.out/'summary.json').write_text(json.dumps(summary,indent=2))
        print('G6_MODEL_DENIAL '+json.dumps(summary),flush=True)
        if not all(summary[k] for k in ('denied','no_model_attempt','no_learned_records')):raise SystemExit(1)
if __name__=='__main__':main()
