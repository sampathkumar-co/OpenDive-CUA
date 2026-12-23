"""Collect consent-gated native AT-SPI evidence from a real local GTK fixture."""
import argparse,json,os,pathlib,subprocess,tempfile,time,hashlib

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser()
p.add_argument("--binary",type=pathlib.Path,required=True)
p.add_argument("--out",type=pathlib.Path,required=True)
a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False)
binary=a.binary.resolve()
fixture=subprocess.Popen(["/usr/bin/python3","tools/g2_gtk_fixture.py"],stdout=subprocess.PIPE,text=True)
try:
    assert fixture.stdout.readline().strip()=="READY"
    with tempfile.TemporaryDirectory() as d:
        root=pathlib.Path(d)
        plan=root/"plan.json"
        plan.write_text(json.dumps({"version":1,"steps":[{"type":"desktop_observe","pid":fixture.pid,"samples":3},{"type":"desktop_observe","pid":fixture.pid,"samples":1}]}))
        cmd=[str(binary),str(root),"--execute","--trusted-workspace","--desktop","--plan",str(plan)]
        # Wait for asynchronous accessibility registration, not for an invented successful result.
        time.sleep(2)
        denied=subprocess.run(cmd,input="n\n",text=True,capture_output=True,timeout=20)
        assert denied.returncode!=0 and "action declined" in denied.stderr,denied.stderr
        partial=subprocess.run(cmd,input="y\nn\n",text=True,capture_output=True,timeout=20)
        assert partial.returncode!=0 and "action declined" in partial.stderr,partial.stderr
        assert len([json.loads(l) for l in partial.stdout.splitlines() if json.loads(l).get("ok") is True])==1
        result=subprocess.run(cmd,input="y\ny\n",text=True,capture_output=True,timeout=20)
        (a.out/"stdout.jsonl").write_text(result.stdout)
        (a.out/"stderr.txt").write_text(result.stderr)
        assert result.returncode==0,result.stderr
        events=[json.loads(line) for line in result.stdout.splitlines() if line]
        approved=[e for e in events if e.get("ok") is True]
        assert len(approved)==2,events
        first,second=[e["observation"] for e in approved]
        assert first["worker_pid"]==second["worker_pid"]
        assert [first["session_action_index"],second["session_action_index"]]==[1,2]
        assert len(second["frames"])==1
        event=approved[0]
        assert event["ok"] is True
        obs=event["observation"]
        assert obs["adapter"]=="linux_atspi_read_only" and obs["session_initializations"]==1
        assert len(obs["frames"])==3
        for frame in obs["frames"]:
            assert frame["pid"]==fixture.pid and frame["complete"]
            assert any(n["role"] in ("button","push button") and n["label"]=="Verify fixture" for n in frame["nodes"]),frame
        assert "PRIVATE_FIXTURE_CANARY_752" not in result.stdout
        summary={"revision":subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip(),
                 "binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
                 "real_gtk_fixture":True,"frames":len(obs["frames"]),
                 "observation_us":obs["observation_us"],"consent_denied":True,"password_canary_absent":True,
                 "persistent_worker_verified":True,"second_approval_denial_verified":True,
                 "worker_pid":first["worker_pid"],"scope":"read-only Linux fixture; not G2 interactive task qualification"}
        (a.out/"summary.json").write_text(json.dumps(summary,indent=2)+"\n")
        print(json.dumps(summary,indent=2))
finally:
    fixture.terminate()
    try:fixture.wait(timeout=5)
    except subprocess.TimeoutExpired:fixture.kill();fixture.wait()
