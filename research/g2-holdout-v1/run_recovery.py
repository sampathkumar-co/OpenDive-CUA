"""Run the frozen 50 x 3 recovery replay locally. No installation or elevation."""
import argparse,hashlib,json,os,pathlib,subprocess,sys
root=pathlib.Path(__file__).resolve().parents[2]
here=pathlib.Path(__file__).resolve().parent
p=argparse.ArgumentParser();p.add_argument("--revision",required=True);p.add_argument("--binary",required=True,type=pathlib.Path);p.add_argument("--out",required=True,type=pathlib.Path);a=p.parse_args()
assert __debug__ and os.name=="nt" and os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")=="1"
import ctypes as C
assert not C.windll.shell32.IsUserAnAdmin(),"do not elevate"
assert subprocess.check_output(["git","rev-parse","HEAD"],cwd=root,text=True).strip()==a.revision
assert not subprocess.check_output(["git","status","--porcelain","--untracked-files=no"],cwd=root,text=True).strip()
binary=a.binary.resolve();digest=hashlib.sha256(binary.read_bytes()).hexdigest()
manifest=here/"manifest.json";raw=manifest.read_text(encoding="utf8")
assert hashlib.sha256(raw.encode()).hexdigest()=="ea377905fc5ad36df468525112f2b1c7c5c0ae44b3f7c13c2f245f9fb0a1f88e"
out=a.out.resolve();out.mkdir(parents=True,exist_ok=False)
metadata=dict(revision=a.revision,binary_sha256=digest,manifest_sha256=hashlib.sha256(raw.encode()).hexdigest(),planned=150,qualification=False)
(out/"run-metadata.json").write_text(json.dumps(metadata,indent=2),encoding="utf8")
apps=json.loads(raw)["apps"]
for rep in range(1,4):
    for app in apps:
        target=out/("holdout-"+app["id"])/str(rep)
        cmd=[sys.executable,str(here/"physical_recovery.py"),"--binary",str(binary),"--manifest",str(manifest),"--app",app["id"],"--out",str(target),"--revision",a.revision,"--binary-sha256",digest]
        # Keep infrastructure errors and partial output. No replay of writes.
        log=out/f'{app["id"]}-{rep}.log'
        with log.open("xb") as stream:
            rc=subprocess.run(cmd,cwd=root,stdout=stream,stderr=subprocess.STDOUT).returncode
        print("G2_RECOVERY_BATCH",app["id"],rep,rc,flush=True)
        if rc!=0:
            print("Runner infrastructure or cleanup failure; stop further actions and preserve partial evidence.",flush=True)
            subprocess.run([sys.executable,str(here/"aggregate_recovery.py"),str(out)],cwd=root)
            raise SystemExit(2)
raise SystemExit(subprocess.run([sys.executable,str(here/"aggregate_recovery.py"),str(out)],cwd=root).returncode)
