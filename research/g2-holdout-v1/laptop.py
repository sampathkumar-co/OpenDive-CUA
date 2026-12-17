"""Run the frozen public transfer manifest sequentially on an opted-in Windows desktop."""
import hashlib,json,os,pathlib,subprocess,sys
here=pathlib.Path(__file__).resolve().parent
root=here.parents[1]
os.chdir(root)
if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":raise SystemExit("physical opt-in required")
binary=root/"target/debug/opendive.exe"
out=pathlib.Path(sys.argv[1]).resolve()
out.mkdir(parents=True,exist_ok=False)
manifest=here/"manifest.json"
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
digest=sha(binary)
meta=dict(source=subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip(),binary=digest,manifest=sha(manifest),platform=sys.getwindowsversion().build)
(out/"metadata.json").write_text(json.dumps(meta))
apps=json.loads(manifest.read_text())["apps"]
for app in apps:
    for rep in range(1,4):
        dest=out/("holdout-"+app["id"])/str(rep)
        assert sha(binary)==digest
        with (out/"raw.log").open("a",encoding="utf8") as log:
            subprocess.run([sys.executable,str(here/"physical.py"),"--binary",str(binary),"--manifest",str(manifest),"--app",app["id"],"--out",str(dest)],check=True,stdout=log,stderr=subprocess.STDOUT,timeout=260)
        rows=[json.loads(line) for line in (dest/"trials.jsonl").read_text().splitlines()]
        assert len(rows)==5 and all(r["owned_process_cleanup"] for r in rows)
        print(app["id"],rep,sum(r["verified"] for r in rows),flush=True)
with (out/"score.log").open("w") as log:
    score=subprocess.run([sys.executable,str(here/"aggregate.py"),str(out)],stdout=log)
sys.exit(score.returncode)
