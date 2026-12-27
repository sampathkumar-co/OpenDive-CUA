"""Interactive public HTTPS session. Exact GET grants and no browser network pass-through.

Trusted Python callers only. Keep a process deadline and OS isolation around
the worker. Never give untrusted page content authority to grant another URL.
"""
import json
import time
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
from g3_browser import Browser, MAX_STEPS, MAX_TEXT
from g3_https_origin import scope, fetch, post_fields, verify_redirect, MAX_RESEARCH_DOCUMENT


class PublicSession(Browser):
    def __init__(self, urls, authorize, *, scripts=(), posts=(), redirects=(), research_only=False):
        if not isinstance(urls, (list, tuple)) or not 1 <= len(urls) <= 32:
            raise ValueError("provide 1..32 public URLs")
        if research_only and (len(urls)>3 or scripts or posts or redirects):
            raise ValueError("invalid read-only research grant")
        self.research_only = research_only
        self.research_bytes_remaining = 6*MAX_RESEARCH_DOCUMENT
        self.urls = frozenset(urls)
        if len(urls)+len(scripts)+len(posts)>32:
            raise ValueError("session grant budget")
        self.scripts = frozenset(scripts)
        self.posts = frozenset(posts)
        for url in self.urls | self.scripts | self.posts:
            scope(url, "https://" + urlsplit(url).netloc)
        self.redirects={}
        for source,destination in redirects:
            if (source not in self.urls or destination not in self.urls or
                    urlsplit(source).netloc!=urlsplit(destination).netloc or
                    source==destination or source in self.redirects or
                    destination in self.redirects or source in self.redirects.values()):
                raise ValueError("invalid redirect pair")
            self.redirects[source]=destination
        if authorize({"redirects":dict(self.redirects),"method": "GET", "urls": sorted(self.urls),
                      "interactive": True, "requests": 64, "scripts": sorted(self.scripts), "post_endpoints":sorted(self.posts)}) is not True:
            raise PermissionError("public session declined")
        self._opening_tab = False
        self._created_tab = None
        self.remaining = 64
        self._initialize("public_https", None, None)

    def allowed_url(self, url):
        return url in self.urls

    def _get(self, url, script=False):
        permitted = self.scripts if script else self.urls
        if url not in permitted or self.remaining <= 0 or self.bad:
            raise PermissionError("request outside session grant")
        self.remaining -= 1
        if self.research_only and self.research_bytes_remaining<MAX_RESEARCH_DOCUMENT:
            raise ValueError("research session download budget exhausted")
        result=fetch(url, "https://" + urlsplit(url).netloc,
                     lambda request: request["url"] in permitted, interactive=True, script=script,
                     research_document=self.research_only)
        if self.research_only:
            self.research_bytes_remaining-=result["bytes"]
        return result

    def _route(self, route):
        req = route.request
        started = time.perf_counter_ns()
        try:
            if (req.method != "GET" or req.post_data_buffer is not None or
                    req.frame != self.page.main_frame or
                    req.resource_type not in ("document", "xhr", "fetch", "script") or
                    req.redirected_from is not None or
                    (self.research_only and req.resource_type!="document")):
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
                                                    java_script_enabled=not self.research_only,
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

    def _unexpected_page(self,p):
        if self._opening_tab and self._created_tab is None:
            self._created_tab=p
            return
        super()._unexpected_page(p)

    def _open_link_tab(self,a,approve,pin):
        # Open a declarative link in a new tab without running click handlers.
        source=self.page.url
        if (pin!="exact" or self.steps>=MAX_STEPS or self.remaining<1 or
                set(a)!={"type","id","url","expected_title"} or
                not all(isinstance(v,str) and 0<len(v)<=MAX_TEXT for v in a.values()) or
                source not in self.urls or a["url"] not in self.urls or
                a["url"] in self.redirects or source==a["url"] or
                urlsplit(source).netloc!=urlsplit(a["url"]).netloc):
            raise ValueError("invalid popup grant")
        a=dict(a)
        if approve({"source_url":source,"action":dict(a)}) is not True:
            raise PermissionError("popup declined")
        self.steps+=1
        begin=time.perf_counter_ns()
        parent=self.page
        link=self.locator(a["id"])
        try:
            def validate():
                self.revalidate(link,a["id"])
                if not link.is_visible() or not link.evaluate("""(e,url)=>e.tagName==='A' &&
                    e.isConnected && e.target==='_blank' && e.href===url &&
                    !e.hasAttribute('download') && !e.hasAttribute('onclick') &&
                    !e.hasAttribute('ping') && e.getAttribute('aria-disabled')!=='true'""",a["url"]):
                    raise ValueError("unsupported popup link")
                if self.bad or self.page.url!=source:
                    raise ValueError("stale popup source")
            validate()
            self._opening_tab=True
            start=time.perf_counter_ns()
            try:
                child=self.context.new_page()
            finally:
                self._opening_tab=False
            if self._created_tab is not child or len(self.context.pages)!=2 or child.url!="about:blank":
                raise RuntimeError("ambiguous popup")
            self._created_tab=None
            child.on("download",lambda _:self._poison())
            child.set_default_timeout(2000)
            child.set_default_navigation_timeout(10000)
            validate()
        finally:
            link.dispose()
        self.page=child
        route_start=len(self.route_us)
        response=child.goto(a["url"],wait_until="domcontentloaded")
        end=time.perf_counter_ns()
        if response is None or not response.ok or parent.url!=source or child.url!=a["url"] or self.bad:
            raise RuntimeError("popup navigation failed")
        if child.title()!=a["expected_title"]:
            raise RuntimeError("popup title mismatch")
        parent.close()
        if self.bad or self.context.pages!=[child] or child.url!=a["url"] or child.title()!=a["expected_title"]:
            raise RuntimeError("unstable popup")
        done=time.perf_counter_ns()
        return {"type":"public_popup","verified":True,"popup_mode":"declarative_link_new_tab",
                "prepare_us":(start-begin)//1000,"dispatch_us":(end-start)//1000,
                "verify_us":(done-end)//1000,"verified_us":(done-begin)//1000,
                "route_us":sum(self.route_us[route_start:])}

    def _research(self, action, approve, pin):
        import re

        kind=action["type"]
        source=self.page.url
        fields={
            "public_research_text":{"type","terms"},
            "open_public_research_tab":{"type","from","url","tab"},
            "switch_tab":{"type","from","expected_url","tab"},
        }[kind]
        if (set(action)!=fields or pin!="exact" or source not in self.urls or
                self.steps>=MAX_STEPS or self.bad):
            raise ValueError("research action outside grant")
        if kind!="public_research_text":
            target=action["url"] if kind=="open_public_research_tab" else action["expected_url"]
            if (source!=action["from"] or target not in self.urls or target==source or
                    not isinstance(action["tab"],str) or not re.fullmatch(r"[a-zA-Z0-9_-]{1,32}",action["tab"])):
                raise ValueError("research tab outside grant")
        if approve({"source_url":source,"action":dict(action)}) is not True or self.page.url!=source:
            raise PermissionError("research approval declined or stale")
        self.steps+=1
        start=time.perf_counter_ns()
        if not self.tabs:
            self.tabs={"main":self.page}
        if kind=="public_research_text":
            terms=action["terms"]
            if (not isinstance(terms,list) or len(terms)>16 or
                    any(not isinstance(term,str) or not 1<=len(term.encode("utf-8"))<=64 or
                        any(not ch.isalnum() and ch not in ".-" for ch in term) for term in terms)):
                raise ValueError("invalid research terms")
            document=self.page.evaluate_handle("document")
            try:
                passages=self.page.evaluate(r"""terms => {
                  const root=document.querySelector('main,article')||document.body;
                  const result=[];
                  if(!root)return result;
                  const seen=new Set();
                  const utf8=new TextEncoder();
                  const walker=document.createTreeWalker(root,NodeFilter.SHOW_ELEMENT);
                  let visited=0,el;
                  let examined=0;
                  while((el=walker.nextNode())&&++visited<=12000&&examined<400000&&result.length<2400){
                    if(!el.matches('p,li,dd,blockquote,pre')||
                        el.closest('nav,footer,header,form,[contenteditable],[hidden],[inert],[aria-hidden="true"]')||
                        !el.getClientRects().length||getComputedStyle(el).visibility!=='visible')continue;
                    const rendered=el.innerText||'';
                    const remaining=400000-examined;
                    const raw=rendered.slice(0,remaining);
                    examined+=raw.length;
                    const chunks=el.tagName==='PRE'?raw.split(/\n\s*\n/):[raw];
                    if(rendered.length>remaining)chunks.pop();
                    for(let index=0;index<chunks.length;index++){
                      if(result.length>=2400)break;
                      let chunk=chunks[index];
                      if(el.tagName==='PRE'&&index>0&&chunk.trim().length<=140&&
                          !/[.!?]\s*$/.test(chunk.trim())&&/[.:]\s*$/.test(chunks[index-1].trim())&&
                          utf8.encode(chunks[index-1]+chunk).length<=840){
                        chunk=chunks[index-1]+' '+chunk;
                      }
                      const text=chunk.replace(/[\x00-\x20\x7f]+/g,' ').trim();
                      if(!text||seen.has(text)||utf8.encode(text).length>850)continue;
                      seen.add(text);
                      const normalized=text.toLowerCase();
                      const words=normalized.split(/[^\p{L}\p{N}_.-]+/u).filter(Boolean)
                        .map(word=>word.replace(/^[.-]+|[.-]+$/g,''));
                      const matches=terms.map(term=>words.reduce((n,word)=>n+Number(word===term),0));
                      result.push({text,matches,index:result.length});
                    }
                  }
                  const frequency=terms.map((_,i)=>result.reduce((n,item)=>n+Number(item.matches[i]>0),0));
                  for(const item of result){
                    const weights=item.matches.map((n,i)=>n?
                        (1+Math.log((result.length+1)/(frequency[i]+1)))*(1+Math.min(n-1,2)/2):0);
                    item.score=weights.reduce((sum,weight)=>sum+weight,0)+Math.max(0,...weights)/2;
                    if(/[.!?]$/.test(item.text))item.score+=0.35;
                  }
                  return result.sort((a,b)=>b.score-a.score||a.index-b.index).slice(0,9).map(item=>item.text);
                }""",terms)
                title=self.page.title()[:160]
                if self.page.url!=source or not self.page.evaluate("old=>old===document",document):
                    raise ValueError("research document changed during observation")
            finally:
                document.dispose()
            details={"url":source,"title":title,"passages":passages,"authorization":"observation_only",
                     "open_tabs":len(self.tabs),"document_bound":True}
        elif kind=="switch_tab":
            details=self._tab_step(action)
        else:
            tab=action["tab"]
            if tab in self.tabs or tab in self.closed_tabs or len(self.tabs)>=3 or target in self.redirects:
                raise ValueError("invalid public research tab")
            self._pin_active_tab()
            previous=self.active_tab
            self.opening_events=[]
            try:
                page=self.context.new_page()
                if self.opening_events!=[page] or page.url!="about:blank":
                    raise RuntimeError("unexpected research tab")
            finally:
                self.opening_events=None
            page.on("download",lambda _:self._poison())
            page.set_default_timeout(2000)
            page.set_default_navigation_timeout(10000)
            self.tabs[tab]=page
            self._take_tab(tab,page)
            response=page.goto(target,wait_until="domcontentloaded")
            if (response is None or not response.ok or page.url!=target or self.bad or
                    len(self.context.pages)!=len(self.tabs)):
                raise RuntimeError("research navigation failed its exact destination check")
            self._check_saved_tab(previous,source)
            details={"tab":tab,"url":target,"open_tabs":len(self.tabs)}
        elapsed=(time.perf_counter_ns()-start)//1000
        return dict(details,type=kind,verified=True,prepare_us=0,dispatch_us=elapsed,
                    verify_us=0,verified_us=elapsed,route_us=0)

    def _execute(self, a, approve, pin):
        if a.get("type") in ("public_research_text","open_public_research_tab","switch_tab"):
            return self._research(a,approve,pin)
        if a.get("type")=="public_popup":
            return self._open_link_tab(a,approve,pin)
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
        if a.get("type") in ("open","navigate") and a.get("url") in self.redirects:
            fields={"type","url"}
            if a["type"]=="navigate":
                fields.add("expected_title")
                if not isinstance(a.get("expected_title"),str) or len(a["expected_title"])>MAX_TEXT:
                    raise ValueError("invalid title")
            if set(a)!=fields or self.steps>=MAX_STEPS or self.remaining<2 or pin!="exact":
                raise ValueError("invalid redirect navigation")
            a=dict(a)
            destination=self.redirects[a["url"]]
            source=self.page.url
            if approve({"source_url":source,"action":dict(a),"redirect_to":destination}) is not True:
                raise PermissionError("navigation declined")
            if self.bad or self.page.url!=source:
                raise ValueError("stale page before redirect")
            self.remaining-=1
            start=time.perf_counter_ns()
            status=verify_redirect(a["url"],destination)
            redirect_us=(time.perf_counter_ns()-start)//1000
            # Navigate Chromium to the real final URL so relative links, origin,
            # security headers and document identity are not assigned to an alias.
            result=super()._execute(dict(a,url=destination),
                lambda _: self.page.url==source and not self.bad,pin)
            done=time.perf_counter_ns()
            elapsed=(done-start)//1000
            result.update(redirect_status=status,redirect_from=a["url"],
                          redirect_us=redirect_us,dispatch_us=result["dispatch_us"]+redirect_us,
                          verified_us=elapsed)
            return result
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
