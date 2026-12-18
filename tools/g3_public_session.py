"""Interactive public HTTPS session. Exact GET grants and no browser network pass-through.

Trusted Python callers only. Keep a process deadline and OS isolation around
the worker. Never give untrusted page content authority to grant another URL.
"""
import json
import time
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
from g3_browser import Browser, MAX_STEPS, MAX_TEXT
from g3_https_origin import scope, fetch, post_fields


class PublicSession(Browser):
    def __init__(self, urls, authorize, *, scripts=(), posts=()):
        if not isinstance(urls, (list, tuple)) or not 1 <= len(urls) <= 32:
            raise ValueError("provide 1..32 public URLs")
        self.urls = frozenset(urls)
        if len(urls)+len(scripts)+len(posts)>32:
            raise ValueError("session grant budget")
        self.scripts = frozenset(scripts)
        self.posts = frozenset(posts)
        for url in self.urls | self.scripts | self.posts:
            scope(url, "https://" + urlsplit(url).netloc)
        if authorize({"method": "GET", "urls": sorted(self.urls),
                      "interactive": True, "requests": 64, "scripts": sorted(self.scripts), "post_endpoints":sorted(self.posts)}) is not True:
            raise PermissionError("public session declined")
        self.remaining = 64
        self._initialize("public_https", None, None)

    def allowed_url(self, url):
        return url in self.urls

    def _get(self, url, script=False):
        permitted = self.scripts if script else self.urls
        if url not in permitted or self.remaining <= 0 or self.bad:
            raise PermissionError("request outside session grant")
        self.remaining -= 1
        return fetch(url, "https://" + urlsplit(url).netloc,
                     lambda request: request["url"] in permitted, interactive=True, script=script)

    def _route(self, route):
        req = route.request
        started = time.perf_counter_ns()
        try:
            if (req.method != "GET" or req.post_data_buffer is not None or
                    req.frame != self.page.main_frame or
                    req.resource_type not in ("document", "xhr", "fetch", "script") or
                    req.redirected_from is not None):
                self.blocked.append(req.resource_type)
                route.abort()
                return
            script=req.resource_type=="script"
            if (req.url not in (self.scripts if script else self.urls)
                    or (req.resource_type!="document" and
                        (self.page.url not in self.urls or urlsplit(req.url).netloc!=urlsplit(self.page.url).netloc))):
                self.blocked.append("unapproved")
                route.abort()
                return
            result = self._get(req.url,script)
            headers = result["security_headers"]
            headers["cache-control"] = "no-store"
            headers["content-type"] = result["media"] + "; charset=utf-8"
            route.fulfill(status=200, headers=headers, body=result["body"].encode())
        except Exception:
            self.bad = True
            route.abort()
        finally:
            self.route_us.append((time.perf_counter_ns() - started) // 1000)

    def __enter__(self):
        try:
            self.pw = sync_playwright().start()
            self.browser = self.pw.chromium.launch(headless=True, chromium_sandbox=True,
                args=["--disable-background-networking", "--disable-quic",
                      "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                      "--host-resolver-rules=MAP * ~NOTFOUND",
                      "--proxy-server=http://127.0.0.1:0", "--proxy-bypass-list=<-loopback>"])
            self.context = self.browser.new_context(offline=True, service_workers="block",
                                                    accept_downloads=False)
            self.context.route("**/*", self._route)
            self.context.route_web_socket("**/*", lambda ws: ws.close())
            self.page = self.context.new_page()
            self.context.on("page", self._unexpected_page)
            self.page.on("download", lambda _: self._poison())
            self.page.set_default_timeout(2000)
            self.page.set_default_navigation_timeout(10000)
            return self
        except Exception:
            self.__exit__(None, None, None)
            raise

    def _execute(self, a, approve, pin):
        if a.get("type") == "public_post":
            if (self.steps>=MAX_STEPS or pin!="exact" or self.remaining<3 or
                set(a)!={"type","url","fields","form","verify_url","before","expected"} or
                a["url"] not in self.posts or a["verify_url"] not in self.urls or
                urlsplit(a["url"]).netloc!=urlsplit(a["verify_url"]).netloc or
                a["before"]==a["expected"]):
                raise ValueError("invalid scoped write")
            a=json.loads(json.dumps(a,allow_nan=False))
            if approve(json.loads(json.dumps(a))) is not True:
                raise PermissionError("write declined")
            self.steps+=1
            def matches(expected):
                r=self._get(a["verify_url"])
                return r["media"]=="application/json" and self.json_matches(r["body"],expected)
            start=time.perf_counter_ns()
            if not matches(a["before"]):
                raise ValueError("stale API precondition")
            dispatch=time.perf_counter_ns()
            self.remaining-=1
            status=post_fields(a["url"],a["fields"],a["form"])
            end=time.perf_counter_ns()
            if not matches(a["expected"]):
                raise RuntimeError("uncertain mutation, no replay")
            done=time.perf_counter_ns()
            return {"type":"public_post","status":status,"verified":True,
                    "prepare_us":(dispatch-start)//1000,"dispatch_us":(end-dispatch)//1000,
                    "verify_us":(done-end)//1000,"verified_us":(done-start)//1000,"route_us":0}
        if a.get("type") != "api_get":
            source = self.page.url
            def bound_approval(action):
                accepted = approve({"source_url": source, "action": action})
                return accepted is True and self.page.url == source and not self.bad
            return super()._execute(a, bound_approval, pin)
        if (self.steps >= MAX_STEPS or pin != "exact" or
                set(a) != {"type", "url", "expected"} or
                len(json.dumps(a["expected"], allow_nan=False)) > MAX_TEXT):
            raise ValueError("invalid API request")
        a = json.loads(json.dumps(a))
        if approve(json.loads(json.dumps(a))) is not True:
            raise PermissionError("API request declined")
        self.steps += 1
        start = time.perf_counter_ns()
        result = self._get(a["url"])
        end = time.perf_counter_ns()
        if result["media"] != "application/json" or not self.json_matches(result["body"], a["expected"]):
            raise RuntimeError("API postcondition failed")
        done = time.perf_counter_ns()
        return {"type": "api_get", "verified": True, "dispatch_us": (end-start)//1000,
                "verified_us": (done-start)//1000, "verify_us": (done-end)//1000,
                "prepare_us": 0, "route_us": 0}
