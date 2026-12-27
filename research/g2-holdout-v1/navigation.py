"""Verified, bounded navigation of a caller-supplied sequence of containers."""
from capabilities import plan,identity,Refusal
from owned import resolve,candidates

def navigate(tree,eligible,session,steps,observe,approve):
    """Rediscover each step. No writes to content, embedded commands or retries."""
    if not 1<=len(steps)<=4:raise Refusal("navigation length")
    for g in steps:
        if set(g)!={"op","role","name"} or g["op"] not in ("select","expand","open") or not g["name"].strip():
            raise Refusal("only named selection or expansion")
    seen=set()
    results=[]
    for goal in steps:
        row={}
        root,c,scope=resolve(tree,eligible,session,goal,row)
        t=c["target"]
        key=(root["handle"],t["process_created"],tuple(t["runtime"]))
        if key in seen:raise Refusal("repeated navigation target")
        seen.add(key)
        before=observe(root,goal)
        action,check=plan(c,goal,before)
        if action["type"] not in ("desktop_uia_select","desktop_uia_expand"):
            raise Refusal("navigation operation")
        if not approve(action):raise Refusal("not approved")
        if not tree.owns(root["pid"]) or candidates(tree,eligible)!=scope:
            raise Refusal("scope changed")
        reply=session.act(action)
        if not reply.get("verified") or not tree.owns(root["pid"]):raise Refusal("unverified dispatch")
        after=observe(root,goal)
        identity(c,after)
        if not check(after):raise Refusal("state mismatch")
        results.append({"action":action["type"],"dispatch_us":reply["dispatch_us"],"verified":True})
    return results
