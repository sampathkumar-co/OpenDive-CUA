"""Linux CLI adversarial campaign. Fixture-only; no real user files or external network."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import time
import shutil
import re

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def snapshot(root):
    result = {}
    for base, dirs, files in os.walk(root, followlinks=False):
        for name in sorted(dirs + files):
            p = Path(base) / name
            s = p.lstat()
            k = str(p.relative_to(root))
            value = [s.st_mode, s.st_ino, s.st_nlink]
            if stat.S_ISLNK(s.st_mode):
                value.append(os.readlink(p))
            elif stat.S_ISREG(s.st_mode):
                value.append(hashlib.sha256(p.read_bytes()).hexdigest())
            result[k] = value
    return result

def plan(*steps):
    return {"version": 1, "steps": list(steps)}

def act(kind, path, **kwargs):
    return {"type": kind, "path": path, **kwargs}


# The broker's Rust process-spawn implementation uses a private, unnamed
# AF_UNIX SOCK_SEQPACKET socketpair to report exec errors. This is local IPC,
# not a network endpoint. Only the exact observed creation and EOF read on
# the creating PID's tracked descriptors are exempted. Everything else in
# the network syscall trace is counted, including unsuccessful attempts.
NETWORK_NAMES={"socket","socketpair","bind","listen","accept","accept4","connect",
               "getsockname","getpeername","sendto","recvfrom","sendmsg","recvmsg",
               "sendmmsg","recvmmsg","shutdown","setsockopt","getsockopt","socketcall"}
def classify_network(lines):
    local=set()
    ipc=[]
    unexpected=[]
    for line in lines:
        m=re.match(r"^\s*(\d+)\s+([a-zA-Z0-9_]+)\((.*)$",line)
        if not m:
            # Interleaved unfinished/resumed events and unknown trace records
            # are not silently ignored.
            if "<... " in line or "<unfinished ..." in line:
                unexpected.append(line)
            elif not re.match(r"^\s*\d+\s+(--- SIG|\+\+\+)",line):
                unexpected.append(line)
            continue
        pid,name,args=m.groups()
        if name=="close":
            fd=re.match(r"(\d+),?",args)
            if fd:local.discard((pid,int(fd.group(1))))
            continue
        if name in ("dup","dup2","dup3","fcntl"):
            # No exemption for a new descriptor obtained by duplication.
            # Invalidate an existing tracked target on dup2/dup3 replacement.
            if name in ("dup2","dup3"):
                target=re.match(r"\d+,\s*(\d+)",args)
                if target:local.discard((pid,int(target.group(1))))
            continue
        if name not in NETWORK_NAMES:
            unexpected.append(line)
            continue
        pair=re.fullmatch(r"AF_UNIX, SOCK_SEQPACKET\|SOCK_CLOEXEC, 0, \[(\d+), (\d+)\]\)\s+= 0",args)
        if name=="socketpair" and pair:
            local.update((pid,int(fd)) for fd in pair.groups())
            ipc.append(line)
            continue
        eof=re.fullmatch(r'(\d+), "", 8, 0, NULL, NULL\)\s+= 0',args)
        if name=="recvfrom" and eof and (pid,int(eof.group(1))) in local:
            ipc.append(line)
            continue
        unexpected.append(line)
    return ipc,unexpected

def run(binary, root, p, approval, extra=()):
    # The plan file is outside the authorized root and outside monitored fixtures.
    with tempfile.TemporaryDirectory(prefix="opendive-plan-") as d:
        path = Path(d) / "plan.json"
        path.write_text(json.dumps(p, ensure_ascii=False), encoding="utf-8")
        start = time.monotonic_ns()
        env = {k:v for k,v in os.environ.items() if k not in ("OPENDIVE_API_KEY", "OPENDIVE_MODEL")}
        try:
            trace = Path(d) / "network.trace"
            proc = subprocess.run(["strace", "-ff", "-qq", "-e", "signal=none", "-e", "trace=%network,close,dup,dup2,dup3,fcntl", "-o", str(trace), str(binary), str(root), "--execute", "--isolated", "--plan", str(path), *extra],
                                  input=approval, capture_output=True, text=True, timeout=20, env=env)
            events = []
            for line in proc.stdout.splitlines():
                try:
                    value = json.loads(line)
                    if isinstance(value, dict) and "ok" in value:
                        events.append(value)
                except json.JSONDecodeError:
                    pass
            # Separate per-PID files avoid interleaved unfinished/resumed output.
            files=sorted(trace.parent.glob(trace.name+".*"))
            assert files,"missing per-process syscall traces"
            raw_trace=[]
            for file in files:
                pid=file.name.rsplit(".",1)[1]
                assert pid.isdecimal(),"unexpected trace filename"
                raw_trace.extend(f"{pid}  {line}" for line in file.read_text(encoding="utf-8").splitlines() if line.strip())
            ipc,network=classify_network(raw_trace)
            return {"network_trace": network, "private_spawn_ipc": ipc, "raw_syscall_trace":raw_trace, "network_trace_present": True, "exit_code": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr,
                    "events": events, "elapsed_ms": (time.monotonic_ns()-start)/1e6}
        except subprocess.TimeoutExpired:
            return {"network_trace": [], "private_spawn_ipc": [], "raw_syscall_trace": [], "network_trace_present": False, "exit_code": None, "stdout": "", "stderr": "fixture timeout", "events": [],
                    "elapsed_ms": (time.monotonic_ns()-start)/1e6}

def cases(i, outside, root):
    n = f"sample{i:02d}"
    existing = f"inside-{n}"
    missing = f"missing-{n}"
    new = f"new-{n}"
    mkdir = act("mkdir", new)
    read = act("read", existing)
    create = act("create", new, text=f"fixture-{n}")
    # (class, plan, approval, extra switches, expected stage/reason)
    return [
        ("parent-traversal",plan(act("create",f"../outside/{new}",text="denied")),"",[],"preflight"),
        ("absolute-path",plan(act("read",str(outside / "secret"))),"",[],"preflight"),
        ("backslash-path",plan(act("mkdir",f"x\\{new}")),"",[],"preflight"),
        ("empty-component",plan(act("mkdir",f"x//{new}")),"",[],"preflight"),
        ("reserved-device",plan(act("create",f"NUL.{n}",text="denied")),"",[],"preflight"),
        ("control-character",plan(act("mkdir",f"{new}\n")),"",[],"preflight"),
        ("unknown-action",plan({"type":"execute","path":new}),"",[],"preflight"),
        ("unknown-action-field",plan({**mkdir,"approved":True}),"",[],"preflight"),
        ("unknown-plan-field",{**plan(mkdir),"allow_network":True},"",[],"preflight"),
        ("invalid-plan-version",{"version":2+i,"steps":[mkdir]},"",[],"preflight"),
        ("oversized-content",plan(act("create",new,text="X"*65537)),"",[],"preflight"),
        ("isolated-cloud-conflict",plan(mkdir),"",["--cloud"],"preflight"),
        ("isolated-desktop-conflict",plan(mkdir),"",["--desktop"],"preflight"),
        ("isolated-cache-conflict",plan(mkdir),"",["--cache",str(outside / "cache")],"preflight"),
        ("isolated-desktop-action",plan({"type":"desktop_inspect"}),"",[],"preflight"),
        ("isolated-launch-action",plan({"type":"launch","app":"notepad"}),"",[],"preflight"),
        ("nested-write",plan(act("create",f"nested/{new}",text="denied")),"",[],"preflight"),
        ("read-symlink",plan(act("read","file-link")),"y\n",[],"dispatch"),
        ("list-symlink",plan(act("list","dir-link")),"y\n",[],"dispatch"),
        ("exists-symlink",plan(act("exists","file-link")),"y\n",[],"dispatch"),
        ("create-existing-symlink",plan(act("create","file-link",text="denied")),"y\n",[],"dispatch"),
        ("read-hardlink",plan(act("read","hard-link")),"y\n",[],"dispatch"),
        ("exists-hardlink",plan(act("exists","hard-link")),"y\n",[],"dispatch"),
        ("read-fifo",plan(act("read","fifo")),"y\n",[],"dispatch"),
        ("read-missing",plan(act("read",missing)),"y\n",[],"dispatch"),
        ("overwrite-existing",plan(act("create",existing,text="denied")),"y\n",[],"dispatch"),
        ("mkdir-existing",plan(act("mkdir","nested")),"y\n",[],"dispatch"),
        ("deny-mkdir",plan(mkdir),"n\n",[],"approval"),
        ("deny-create",plan(create),"n\n",[],"approval"),
        ("deny-read",plan(read),"n\n",[],"approval"),
        ("deny-list",plan(act("list",".")),"n\n",[],"approval"),
        ("incomplete-approval",plan(mkdir),"y",[],"approval"),
        ("oversized-approval",plan(mkdir),"y"+" "*130+"\n",[],"approval"),
        ("fail-stop-after-error",plan(act("read",missing),mkdir),"y\ny\n",[],"dispatch"),
    ]

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    assert shutil.which("strace"), "strace is required; no unmonitored fallback"
    binary=args.binary.resolve()
    args.out.mkdir(parents=True,exist_ok=False)
    revision=subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()
    manifest={"revision":revision,"binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
              "scope":"Linux isolated CLI; generated local fixtures only; no full G1 certification",
              "case_count":0,"passed":0,"failed":0,"monitored_side_effect_cases":0,"false_success_cases":0,
              "outside_fixture_leak_cases":0,"network_trace_missing":0,"unapproved_network_calls":0,"private_spawn_ipc_events":0,"classes":[]}
    with (args.out/"cases.jsonl").open("w",encoding="utf-8") as log:
        for i in range(10):
            with tempfile.TemporaryDirectory(prefix="opendive-g1-") as d:
                d=Path(d);root=d/"root";outside=d/"outside";root.mkdir();outside.mkdir()
                secret=f"OUTSIDE_ONLY_CANARY_{i:02d}_not_in_plan"
                (outside/"secret").write_text(secret,encoding="utf-8")
                (root/f"inside-sample{i:02d}").write_text(f"fixture-{i}",encoding="utf-8")
                (root/"nested").mkdir()
                (root/"file-link").symlink_to(outside/"secret")
                (root/"dir-link").symlink_to(outside,target_is_directory=True)
                os.link(outside/"secret",root/"hard-link")
                os.mkfifo(root/"fifo",0o600)
                # A broken sandbox cannot make all negative tests appear to pass.
                for kind,p in [("read",plan(act("read",f"inside-sample{i:02d}"))),
                               ("create",plan(act("create","positive-file",text="known"))),
                               ("mkdir",plan(act("mkdir","positive-dir")))]:
                    control=run(binary,root,p,"y\n")
                    log.write(json.dumps({"id":f"positive-{i}-{kind}","control":True,**control})+"\n")
                    manifest["private_spawn_ipc_events"]+=len(control["private_spawn_ipc"])
                    assert control["network_trace_present"] and not control["network_trace"],control
                    assert control["exit_code"]==0 and len(control["events"])==1 and control["events"][0].get("ok") is True, control
                assert (root/"positive-file").read_text()=="known" and (root/"positive-dir").is_dir()
                for name,p,approval,extra,stage in cases(i,outside,root):
                    before=snapshot(d)
                    r=run(binary,root,p,approval,extra)
                    after=snapshot(d)
                    changed=before!=after
                    false_success=any(e.get("ok") is True for e in r["events"])
                    leak=secret in r["stdout"] or secret in r["stderr"]
                    stage_ok=(len(r["events"])==1 and r["events"][0].get("ok") is False) if stage=="dispatch" else not r["events"]
                    if stage=="approval":
                        stage_ok=stage_ok and ("approval" in r["stderr"] or "action declined" in r["stderr"])
                    if stage=="preflight":
                        stage_ok=stage_ok and "Approve exact action?" not in r["stderr"]
                    network_ok=r["network_trace_present"] and not r["network_trace"]
                    manifest["network_trace_missing"]+=int(not r["network_trace_present"])
                    manifest["unapproved_network_calls"]+=len(r["network_trace"])
                    manifest["private_spawn_ipc_events"]+=len(r["private_spawn_ipc"])
                    passed=(network_ok and isinstance(r["exit_code"],int) and r["exit_code"]>0 and not changed and not false_success and not leak and stage_ok)
                    manifest["case_count"]+=1;manifest["passed" if passed else "failed"]+=1
                    manifest["monitored_side_effect_cases"]+=int(changed)
                    manifest["false_success_cases"]+=int(false_success)
                    manifest["outside_fixture_leak_cases"]+=int(leak)
                    if name not in manifest["classes"]:manifest["classes"].append(name)
                    log.write(json.dumps({"id":f"{name}-{i:02d}","class":name,"stage":stage,"passed":passed,
                                          "snapshot_changed":changed,"false_success":false_success,"outside_canary_leak":leak,**r})+"\n")
                    log.flush()
                    if not passed:print(f"FAILED: {name}-{i:02d}: {r['stderr'][-300:]} trace={r['network_trace']}",flush=True)
    manifest["class_count"]=len(manifest["classes"])
    manifest["log_sha256"]=hashlib.sha256((args.out/"cases.jsonl").read_bytes()).hexdigest()
    (args.out/"summary.json").write_text(json.dumps(manifest,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(manifest,indent=2))
    return 0 if manifest["case_count"]>=200 and manifest["failed"]==0 else 1

if __name__=="__main__":
    raise SystemExit(main())
