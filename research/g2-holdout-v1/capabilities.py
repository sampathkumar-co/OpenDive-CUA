"""Plans from live capabilities. Every write requires a separate broker approval."""
import re,unicodedata

class Refusal(RuntimeError):pass

def normalize(s):
    # Mnemonics, localized whitespace, and presentation ellipses only.
    s=unicodedata.normalize("NFC",s).casefold().strip()
    s=re.sub(r"(?<!&)&(?=[^&\s])","",s).replace("&&","&")
    return " ".join(s.removesuffix("...").removesuffix(chr(8230)).split())

def suggest(controls,goal):
    """Review-only fallback. Never return an executable target."""
    if not goal.get("name"):return None
    key=normalize(goal["name"])
    if not key:return None
    matches=[c for c in controls if c["target"]["role"]==goal["role"] and normalize(c["target"]["name"])==key]
    if len(matches)!=1:return None
    x=matches[0]
    return dict(authorization="review_only",exact=x["target"]["name"]==goal["name"],
                capabilities=[k for k in ("select","expand","invoke","set_value") if x.get(k)])

def identity(c,obs):
    t=c["target"]
    if obs["name"]!=t["name"] or obs["automation_id"]!=t["automation_id"]:
        raise Refusal("independent target mismatch")

def typed_read(c,obs):
    identity(c,obs)
    expected=obs["value"] if obs["value"] is not None else obs["name"]
    if c.get("content") is None or c["content"]!=expected:return False
    if obs["selected"] is not None and c.get("selected") is not obs["selected"]:return False
    if obs["expanded"] in ("Collapsed","Expanded") and c.get("expanded") is not (obs["expanded"]=="Expanded"):return False
    return True

def plan(c,goal,before):
    """Return exactly one action and an independent, typed postcondition."""
    identity(c,before)
    t=c["target"]
    if t["role"]!=goal["role"] or ("name" in goal and t["name"]!=goal["name"]):
        raise Refusal("unapproved selector")
    op=goal["op"]
    if op=="open":
        if c.get("expand") and before["expanded"]=="Collapsed":op="expand"
        elif c.get("select") and before["selected"] is False:op="select"
        elif c.get("invoke") and goal.get("witness"):
            w=goal["witness"]
            if w["root"]!=t["root"] or w["process_created"]!=t["process_created"] or w["runtime"]==t["runtime"]:
                raise Refusal("invalid witness")
            if not isinstance(goal.get("after"),str) or not isinstance(goal.get("before"),str) or goal["before"]==goal["after"]:
                raise Refusal("distinct witness states required")
            return dict(type="desktop_uia_invoke",target=t,witness=w,expected=goal["before"],value=goal["after"]),lambda z:z["name"]==w["name"] and z["automation_id"]==w["automation_id"] and z["value"]==goal["after"]
        else:raise Refusal("no verifiable open operation")
    if op=="select":
        if before["selected"] is True:raise Refusal("already selected; no transition")
        if not c.get("select") or c.get("selected") is not False or before["selected"] is not False:
            raise Refusal("selection unsupported or unverified")
        return dict(type="desktop_uia_select",target=t),lambda z:z["selected"] is True
    if op=="expand":
        if not c.get("expand") or c.get("expanded") is not False or before["expanded"]!="Collapsed":
            raise Refusal("not a collapsed expandable control")
        return dict(type="desktop_uia_expand",target=t,expected=False,value=True),lambda z:z["expanded"]=="Expanded"
    if op=="edit":
        if not c.get("set_value") or c["value"]!=before["value"] or not isinstance(before["value"],str) or before["value"]==goal["value"]:
            raise Refusal("edit precondition missing or unchanged")
        return dict(type="desktop_uia_set_value",target=t,expected=c["value"],value=goal["value"]),lambda z:z["value"]==goal["value"]
    raise Refusal("unsupported operation")
