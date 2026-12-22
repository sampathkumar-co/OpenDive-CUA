"""Compare strict and scoped workspace review through the Workbench broker."""
import argparse
import json
from pathlib import Path

from workbench_objective_regression import CREATE, EXACT, EXISTS, FIELD, MARKER, PARAPHRASE, SOURCE, trial

SCOPE = "Authorize this workspace objective?"
PLAN = "Authorize this exact workspace plan"


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--browser-python",type=Path)
    args=parser.parse_args()
    binary=args.binary.resolve(strict=True)
    folder=args.evidence.resolve()
    folder.mkdir(parents=True)
    rows=[]
    for policy in ("strict","workspace_plan"):
        for name,intent,cloud,action,requirement,strict_count,scoped_count in (
            ("local-exists",EXACT,False,EXISTS,None,3,1),
            ("model-exists",PARAPHRASE,True,EXISTS,"answer",6,2),
            ("model-create","Create receipt.txt with the text iris-735",True,CREATE,"workspace_delivery",7,2),
        ):
            row=trial(binary,folder,f"{policy}-{name}",intent,cloud,action,requirement,False,None,
                initial_extra={"confirmation":policy},decide=lambda prompt,allow,_: allow or prompt.startswith((SCOPE,PLAN)))
            expected = strict_count if policy=="strict" else scoped_count
            assert row["verified"] and row["approvals"]==expected, row
            assert row["model_calls"]==(2 if cloud else 0), row
            expected_files={SOURCE:MARKER}
            if name=="model-create":
                expected_files["receipt.txt"]=MARKER
            assert row["files"]==expected_files,row
            rows.append(row)
    for name in ("denied-plan","revoked-plan","destination-appears","unrelated-destination","denied-scope"):
        def decide(prompt,allow,workspace):
            if prompt.startswith(SCOPE):
                return name!="denied-scope"
            if prompt.startswith(PLAN):
                if name=="revoked-plan":
                    return "revoke"
                if name=="destination-appears":
                    (workspace/"receipt.txt").write_text("independent existing file",encoding="utf-8")
                    return True
                return False
            return allow
        action=CREATE if name!="unrelated-destination" else {**CREATE,"path":"unrelated.txt"}
        row=trial(binary,folder,name,"Create receipt.txt with the text iris-735",True,action,"other",False,None,
            initial_extra={"confirmation":"workspace_plan"},decide=decide,revocable=name=="revoked-plan")
        assert not row["verified"] and not row["steps"],row
        assert row["files"]==({SOURCE:MARKER,"receipt.txt":"independent existing file"} if name=="destination-appears"
            else {SOURCE:MARKER}),row
        if name=="denied-scope":
            assert not row["model_calls"],row
        if name=="revoked-plan":
            assert row["status"]=="cancelled",row
        rows.append(row)
    if args.browser_python:
        def planner(query):
            if "words" in query:
                return {"requirements_by_word":[{"kind":"other","through_word":len(query["words"]),"destination":None}]}
            return {"kind":"form","goals":[{"kind":"fill","label":FIELD,"value":MARKER}],"follow_up":False}
        for policy in ("strict","browser_plan","denied-browser-plan"):
            def decide(prompt,allowed,_):
                if prompt.startswith("Authorize these exact changes"):
                    return policy!="denied-browser-plan"
                return allowed
            expected_change=policy!="denied-browser-plan"
            row=trial(binary,folder,"transfer-"+policy,f"Enter '{MARKER}' in the {FIELD} field.",True,None,"other",
                False,args.browser_python.resolve(strict=True),planner=planner,decide=decide,
                initial_extra={"confirmation":"strict" if policy=="strict" else "browser_plan","filesystem":None})
            assert row["page_witness"]==([MARKER] if expected_change else []),row
            assert row["verified"]==(policy=="browser_plan") and row["approvals"]==(6 if policy=="strict" else 5),row
            rows.append(row)
    (folder/"summary.json").write_text(json.dumps(rows,indent=2),encoding="utf-8")
    for row in rows:
        print(json.dumps({k:row[k] for k in ("name","verified","approvals","model_calls","latency_ms")}))


if __name__=="__main__":
    main()
