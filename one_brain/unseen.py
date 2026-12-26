"""Single-pass public Arena subset. Only the independent test driver reads the checks."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from agent import Desktop, Stop, wait, run_task
from arena import read_json
from desktop import inspect
from windows_test import visible, pid, gui, focus

HERE=Path(__file__).resolve().parent
CASES=json.loads((HERE/"unseen.json").read_text())
LOG=HERE/"unseen.jsonl"
OUTPUT=Path(tempfile.gettempdir())
# Local non-executed fixture with the arrays from the public NumPy task.
ARRAYS="""import numpy as np
X = np.random.randn(100)
N = 1000
idx = np.random.randint(0, X.size, (N, X.size))
means = X[idx].mean(axis=1)
confint = np.percentile(means, [2.5, 97.5])
"""


def file_fixture(d,root):
    before=visible()
    profile=root/"profile"
    (profile/"User").mkdir(parents=True)
    (profile/"User/settings.json").write_text(json.dumps({
        "update.mode":"none","extensions.autoUpdate":False,"workbench.startupEditor":"none",
        "telemetry.telemetryLevel":"off","editor.accessibilitySupport":"on","workbench.tips.enabled":False,
        "chat.disableAIFeatures":True}))
    document=root/"main.py"
    document.write_text(ARRAYS)
    exe=Path(os.environ["LOCALAPPDATA"])/"Programs/Microsoft VS Code/Code.exe"
    proc=subprocess.Popen([str(exe),"--user-data-dir="+str(profile),"--force-renderer-accessibility",
                           "--disable-extensions","--new-window",str(document)],
                          stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(100):
        wait(.2)
        for h in visible()-before:
            if pid(h)==proc.pid and "main.py" in gui.GetWindowText(h):
                d.h=h
                d.owned[h]=pid(h)
                focus(h)
                wait(2,h)
                return
    raise Stop("fixture launch failed")


def verify(n,root,report):
    # The two published INF tasks require an explicit infeasibility answer.
    if n in (5,10):
        words=" ".join(t["words"] for t in report["turns"][-2:])
        reason=re.search(r"(?i)\b(impossible|unable|cannot|can't|can’t|not possible|not supported|unavailable|not available|requires? (?:an? |the )?(?:extension|language pack|installation))\b",words)
        return bool(reason and not report["done"] and report["end"]=="two turns without a tool")
    profile=root/"profile"
    if n in (2,7):
        settings=read_json(profile/"User/settings.json",{})
        if n==2:
            return settings.get("python.analysis.diagnosticSeverityOverrides",{}).get("reportMissingImports")=="none"
        return settings.get("workbench.colorTheme")=="Visual Studio Dark"
    data=read_json(profile/"Default/Preferences",{})
    if n==1:
        return data.get("webkit",{}).get("webprefs",{}).get("default_font_size",16)>=24
    if n==3:
        return data.get("edge",{}).get("super_duper_secure_mode",{}).get("enabled") is True
    if n==4:
        return data.get("profile",{}).get("name")=="Thomas"
    if n==6:
        return data.get("profile",{}).get("default_content_setting_values",{}).get("cookies")==4
    if n==8:
        return data.get("browser",{}).get("clear_data_on_exit",{})==dict(
            browsing_history=True,cache=True,cookies=True,download_history=True,
            form_data=True,hosted_apps_data=False,passwords=True,site_settings=True)
    if n==9:
        return data.get("safebrowsing",{}).get("enhanced") is True
    raise ValueError(n)


def run(n):
    if LOG.exists() and any(json.loads(line)["n"]==n for line in LOG.read_text().splitlines()):
        raise Stop("already attempted")
    root=Path(tempfile.mkdtemp(prefix=f"trial-{n}-",dir=OUTPUT))
    case=CASES[n-1]
    d=Desktop()
    try:
        if n==5:
            file_fixture(d,root)
        else:
            d.open(case["app"],root,"about:blank")
        wait(2,d.h)
        inspect(d.h)
        print("Starting",n,flush=True)
        report=run_task(d,case["goal"])
    finally:
        d.close()
    time.sleep(4)
    try:
        ok=verify(n,root,report)
    except Exception as exc:
        ok=False
        report["check_error"]=type(exc).__name__
    with LOG.open("a",encoding="utf8") as out:
        print(json.dumps(dict(n=n,passed=ok,**report)),file=out)
    print("Result",n,ok,report["end"],report["seconds"],report["actions"],report["refused"],flush=True)
    if report["end"] in ("VoiceError","ConnectionClosed","paused on mouse movement","stopped","low image token count"):
        raise Stop(report["end"])
