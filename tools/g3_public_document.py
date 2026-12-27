"""Bounded G3 public-document browser pilot, separate from mutation broker.

The exact GET is performed by the pinned TLS transport after explicit consent.
Chromium receives the fetched bytes in a disposable offline, script-disabled
context. No site cookies, browser profiles, subresource fetches or actions.
This is a public-document observation pilot, not general website execution.
"""
import argparse
import json
import time
from g3_https_origin import fetch,scope,MAX_BODY

def observe(url,allowed_origin,approve,expected_title=None,*,headed=False):
    scope(url,allowed_origin)
    if expected_title is not None and (not isinstance(expected_title,str) or len(expected_title)>160):
        raise ValueError("invalid title expectation")
    started=time.perf_counter_ns()
    result=fetch(url,allowed_origin,approve)
    if result["media"]!="text/html" or result["url"]!=url:
        raise ValueError("public HTML document required")
    body=result["body"]
    if not isinstance(body,str) or len(body.encode("utf-8"))>MAX_BODY:
        raise ValueError("document budget")
    fetched=time.perf_counter_ns()
    return render_document(url,body,expected_title,headed=headed,
        fetch_us=(fetched-started)//1000)

def render_document(url,body,expected_title=None,*,headed=False,fetch_us=None):
    from playwright.sync_api import sync_playwright
    denied=0
    with sync_playwright() as p:
        browser=p.chromium.launch(headless=not headed,args=["--disable-background-networking"])
        try:
            context=browser.new_context(offline=True,java_script_enabled=False,
                service_workers="block",accept_downloads=False)
            try:
                if context.storage_state()!={"cookies":[],"origins":[]}:
                    raise RuntimeError("nonempty public document context")
                def refuse(route):
                    nonlocal denied
                    denied+=1
                    route.abort()
                context.route("**/*",refuse)
                context.route_web_socket("**/*",lambda ws:ws.close())
                page=context.new_page()
                context.on("page",lambda child:child.close())
                page.on("download",lambda download:download.cancel())
                page.set_default_timeout(2000)
                # No live navigation, scripts, or remote resource loads:
                # render only the explicitly approved and fetched document.
                started=time.perf_counter_ns()
                page.set_content(body,wait_until="domcontentloaded",timeout=3000)
                title=page.title()
                if expected_title is not None and title!=expected_title:
                    raise RuntimeError("public document title mismatch")
                headings=page.locator("h1,h2,h3").all_text_contents()
                if len(headings)>64:
                    raise ValueError("heading budget")
                heading_text=[v.strip()[:160] for v in headings]
                if page.url!="about:blank" or len(context.pages)!=1:
                    raise RuntimeError("unexpected public document navigation")
                if context.storage_state()!={"cookies":[],"origins":[]}:
                    raise RuntimeError("public document context acquired storage")
                return {"source_url":url,"title":title[:160],"headings":heading_text,
                    "fetch_us":fetch_us,"render_observe_us":(time.perf_counter_ns()-started)//1000,
                    "blocked_subresources":denied,"headed":headed,"network_mode":"offline_document",
                    "authorization":"observation_only","input_dispatched":False,
                    "task_outcome_verified":False,"untrusted_content":True,"qualification":False}
            finally:context.close()
        finally:browser.close()

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--url",required=True)
    parser.add_argument("--origin",required=True)
    parser.add_argument("--expected-title")
    parser.add_argument("--headed",action="store_true")
    args=parser.parse_args()
    def approve(action):
        print(json.dumps({"approval_required":True,"action":action}),flush=True)
        return input().strip()=="y"
    print(json.dumps(observe(args.url,args.origin,approve,args.expected_title,headed=args.headed)),flush=True)

if __name__=="__main__":main()
