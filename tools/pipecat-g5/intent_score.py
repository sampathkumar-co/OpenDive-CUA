"""Exact structured action scoring through the existing Rust parser, no execution."""
import json
import os
from pathlib import Path
import subprocess

EXPECTED={
    'list files': {'type':'list','path':'.'},
    'show files': {'type':'list','path':'.'},
    'read file notes dot txt': {'type':'read','path':'notes.txt'},
    'check if notes dot txt exists': {'type':'exists','path':'notes.txt'},
    'list files in documents': {'type':'list','path':'documents'},
    'read the file project notes dot csv': {'type':'read','path':'project notes.csv'},
    'check file invoice dot pdf': {'type':'exists','path':'invoice.pdf'},
    'show files in reports slash december': {'type':'list','path':'reports/december'},
}

def plan(text):
    exe=Path(os.environ['OPENDIVE_G5_PLAN_ORACLE']).resolve()
    output=subprocess.run([str(exe)],input=json.dumps(text)+'\n',text=True,
        capture_output=True,check=True,timeout=10)
    return json.loads(output.stdout)

def score(phrase,events):
    actual=None
    if len(events)==1 and events[0].startswith('TEXT '):
        actual=plan(events[0][5:])
    expected={'version':1,'steps':[EXPECTED[phrase]]}
    return actual==expected,actual

def selftest():
    for phrase,action in EXPECTED.items():
        assert plan(phrase)=={'version':1,'steps':[action]},phrase
    assert score('read file notes dot txt',['TEXT read file notes.txt'])[0]
    assert not score('read file notes dot txt',['TEXT read file note.txt'])[0]
    assert not score('read file notes dot txt',['TEXT read file notes.txt','STOP'])[0]
    for invalid in ('yes','mkdir x','read ../outside','read C:/secret','read CON.txt','do not read notes.txt'):
        assert plan(invalid) is None,invalid
    print('G5_PLAN_ORACLE checks passed',flush=True)
if __name__=='__main__': selftest()
