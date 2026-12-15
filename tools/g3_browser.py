"""Experimental G3 local-origin browser/API executor. Not wired into production CLI.

A trusted caller supplies a fixed loopback origin and an explicit approval
callback. The browser is disposable; no imported cookies, profiles or secrets.
Browser interception is not a general OS-level network sandbox.
"""
from urllib.parse import urlsplit
import json
from playwright.sync_api import sync_playwright

MAX_STEPS=32
MAX_TEXT=4096
MAX_RESPONSE=65536

def origin(url):
    if not isinstance(url,str) or len(url)>2048 or any(ord(c)<33 or ord(c)>126 for c in url) or "\\" in url:
        raise ValueError("invalid URL")
    u=urlsplit(url)
    if u.scheme!="http" or u.hostname!="127.0.0.1" or u.username is not None or u.password is not None:
        raise ValueError("only explicit local IPv4 HTTP fixture origins supported")
    port=u.port
    if port is None or not 1024<=port<=65535 or u.netloc!=f"127.0.0.1:{port}":
        raise ValueError("invalid explicit fixture port")
    return (u.scheme,u.hostname,port)

class Browser:
    def __init__(self,allowed_origin):
        self.allowed=origin(allowed_origin)
        if urlsplit(allowed_origin).path not in ("","/") or urlsplit(allowed_origin).query or urlsplit(allowed_origin).fragment:
            raise ValueError("origin must not contain path, query or fragment")
        self.pw=None
        self.browser=None
        self.context=None
        self.page=None
        self.blocked=[]
        self.bad=False
        self.steps=0
    def allowed_url(self,url):
        try:return origin(url)==self.allowed
        except (ValueError,TypeError):return False
    def __enter__(self):
        try:
            self.pw=sync_playwright().start()
            self.browser=self.pw.chromium.launch(headless=True)
            self.context=self.browser.new_context(service_workers="block",accept_downloads=False)
            def route(r):
                if not self.allowed_url(r.request.url):
                    self.blocked.append(r.request.url)
                    r.abort()
                    return
                # Playwright routing alone is insufficient for redirect chains.
                # Fetch only this approved origin, never follow redirects, and
                # deny all 3xx rather than releasing one into Chromium.
                response=None
                try:
                    response=r.fetch(max_redirects=0,timeout=1500)
                    if 300<=response.status<400 or not self.allowed_url(response.url):
                        self.blocked.append("redirect")
                        r.abort()
                    else:
                        r.fulfill(response=response)
                except Exception:
                    self.bad=True
                    try:r.abort()
                    except Exception:pass
                finally:
                    if response is not None:response.dispose()
            self.context.route("**/*",route)
            # WebSocket traffic is not covered by ordinary request routing.
            def websocket(ws):
                self.blocked.append("websocket")
                ws.close()
            self.context.route_web_socket("**/*",websocket)
            self.page=self.context.new_page()
            self.context.on("page",lambda p:self._unexpected_page(p))
            self.page.on("download",lambda _:self._poison())
            self.page.set_default_timeout(1500)
            self.page.set_default_navigation_timeout(3000)
            return self
        except Exception:
            self.__exit__(None,None,None)
            raise
    def _poison(self):
        self.bad=True
    def _unexpected_page(self,p):
        self.bad=True
        p.close()
    def __exit__(self,*_):
        try:
            if self.context:self.context.close()
        finally:
            try:
                if self.browser:self.browser.close()
            finally:
                if self.pw:self.pw.stop()
    def locator(self,s):
        # Stable fixture-local IDs; no arbitrary selectors, XPath, script or regex.
        if not isinstance(s,str) or not 1<=len(s)<=64 or not all(c.isascii() and (c.isalnum() or c in "-_") for c in s):
            raise ValueError("invalid test ID")
        loc=self.page.get_by_test_id(s)
        if loc.count()!=1:raise ValueError("missing or ambiguous target")
        return loc
    def execute(self,action,approve):
        if self.bad:raise RuntimeError("poisoned session, no replay")
        try:
            return self._execute(action,approve)
        except Exception:
            self.bad=True
            raise
    def _execute(self,a,approve):
        if self.steps>=MAX_STEPS:raise ValueError("step budget exceeded")
        if not isinstance(a,dict):raise ValueError("invalid action")
        kind=a.get("type")
        schemas={"navigate":{"type","url","expected_title"},"read":{"type","id","expected"},
                 "fill":{"type","id","value"},"click":{"type","id","verify_id","expected"},
                 "api_get":{"type","url","expected"}, "select":{"type","id","value"},
                 "check":{"type","id"},"uncheck":{"type","id"},
                 "check_key":{"type","id"},"uncheck_key":{"type","id"},
                 "activate":{"type","id","verify_id","expected"}}
        if kind not in schemas or set(a)!=schemas[kind]:raise ValueError("unsupported action or fields")
        for k,v in a.items():
            if k=="expected" and kind=="api_get":
                if len(json.dumps(v))>MAX_TEXT:raise ValueError("API expectation too large")
            elif not isinstance(v,str) or len(v)>MAX_TEXT:raise ValueError("invalid field")
        if "url" in a and not self.allowed_url(a["url"]):raise ValueError("origin denied")
        if kind not in ("navigate","api_get") and not self.allowed_url(self.page.url):raise ValueError("page origin denied")
        # Snapshot approved payload so the callback cannot mutate it before dispatch.
        a=json.loads(json.dumps(a))
        if approve(json.loads(json.dumps(a))) is not True:raise PermissionError("action denied")
        self.steps+=1
        from time import perf_counter_ns
        overall=perf_counter_ns()
        start=overall
        if kind=="navigate":
            response=self.page.goto(a["url"],wait_until="domcontentloaded")
            if response is None or not response.ok or not self.allowed_url(self.page.url):raise RuntimeError("navigation failed")
            dispatch=perf_counter_ns()-start
            if self.page.title()!=a["expected_title"]:raise RuntimeError("title postcondition failed")
        elif kind=="read":
            loc=self.locator(a["id"]);start=perf_counter_ns()
            if loc.get_attribute("type") in ("password","hidden","file") or not loc.is_visible():raise ValueError("unsafe read target")
            start=perf_counter_ns();actual=loc.inner_text();dispatch=perf_counter_ns()-start
            if actual!=a["expected"]:raise RuntimeError("text postcondition failed")
        elif kind=="fill":
            loc=self.locator(a["id"])
            # Refuse password, hidden, disabled or non-editable elements.
            if loc.get_attribute("type") in ("password","hidden","file") or not loc.is_visible() or not loc.is_editable():raise ValueError("unsafe fill target")
            start=perf_counter_ns();loc.fill(a["value"]);dispatch=perf_counter_ns()-start
            if loc.input_value()!=a["value"]:raise RuntimeError("fill readback failed")
        elif kind in ("check","uncheck","check_key","uncheck_key"):
            loc=self.locator(a["id"])
            if loc.get_attribute("type")!="checkbox" or not loc.is_visible() or not loc.is_enabled():raise ValueError("unsafe checkbox")
            target=kind in ("check","check_key")
            if loc.is_checked()==target:raise ValueError("checkbox postcondition already true")
            start=perf_counter_ns()
            if kind.endswith("_key"):loc.press("Space")
            else:loc.set_checked(target)
            dispatch=perf_counter_ns()-start
            if loc.is_checked()!=target:raise RuntimeError("checkbox readback failed")
        elif kind=="select":
            loc=self.locator(a["id"])
            if not loc.is_visible() or not loc.is_enabled():raise ValueError("unsafe select control")
            start=perf_counter_ns();actual=loc.select_option(value=a["value"]);dispatch=perf_counter_ns()-start
            if actual!=[a["value"]] or loc.input_value()!=a["value"]:raise RuntimeError("select readback failed")
        elif kind in ("click","activate"):
            loc=self.locator(a["id"]);verify=self.locator(a["verify_id"])
            if verify.inner_text()==a["expected"]:raise ValueError("postcondition already true")
            if kind=="activate":
                if loc.get_attribute("type")!="button" or not loc.is_visible() or not loc.is_enabled():raise ValueError("keyboard activation requires an explicit visible enabled button")
                start=perf_counter_ns();loc.press("Enter");dispatch=perf_counter_ns()-start
            else:
                start=perf_counter_ns();loc.click();dispatch=perf_counter_ns()-start
            if self.locator(a["verify_id"]).inner_text()!=a["expected"]:raise RuntimeError("click postcondition failed")
        else:
            # APIRequestContext does not use browser routing; require exact origin
            # again and disable redirects explicitly. No headers or credentials.
            if not self.allowed_url(a["url"]):raise ValueError("API origin denied")
            r=self.context.request.get(a["url"],max_redirects=0,timeout=1500)
            dispatch=perf_counter_ns()-start
            try:
                if not r.ok or not self.allowed_url(r.url):raise RuntimeError("API failed or redirected")
                raw=r.body()
                if len(raw)>MAX_RESPONSE or json.loads(raw)!=a["expected"]:raise RuntimeError("API postcondition failed")
            finally:r.dispose()
        if self.bad or (kind!="api_get" and not self.allowed_url(self.page.url)):raise RuntimeError("unexpected page or origin")
        return {"verified":True,"type":kind,"dispatch_us":dispatch//1000,"verified_us":(perf_counter_ns()-overall)//1000}
