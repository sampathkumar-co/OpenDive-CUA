"""Experimental G3 local-origin browser/API executor. Opt-in loopback-only CLI backend.

A trusted caller supplies a fixed loopback origin and an explicit approval
callback. The browser is disposable; no imported cookies, profiles or secrets.
Browser interception is not a general OS-level network sandbox.
"""
from contextlib import ExitStack, contextmanager
from urllib.parse import urlsplit
import json,http.client,re,time,socket,threading,select
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer

MAX_STEPS=32
MAX_TEXT=4096
MAX_RESPONSE=65536

def origin(url):
    if not isinstance(url,str) or len(url)>2048 or any(ord(c)<33 or ord(c)>126 for c in url) or "\\" in url:
        raise ValueError("invalid URL")
    u=urlsplit(url)
    if u.scheme!="http" or u.hostname not in ("127.0.0.1","192.0.2.1") or u.username is not None or u.password is not None:
        raise ValueError("only explicit local IPv4 HTTP fixture origins supported")
    port=u.port
    if port is None or not 1024<=port<=65535 or u.netloc!=f"{u.hostname}:{port}":
        raise ValueError("invalid explicit fixture port")
    return (u.scheme,u.hostname,port)

class LowLatencyHTTP(http.client.HTTPConnection):
    def connect(self):
        super().connect()
        self.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)

class StatelessLoopback:
    """Single worker, single literal origin, serialized stateless local GETs only.

    No response cache, cookies, browser state, auth or application headers.
    The caller must explicitly select a trusted stateless local transport.
    Never pool public traffic or APIRequestContext traffic.
    """
    def __init__(self,url):
        self.allowed=origin(url)
        if self.allowed[1]!="127.0.0.1":
            raise ValueError("stateless pool requires loopback")
        self.http=LowLatencyHTTP(*self.allowed[1:],timeout=1.5)
        self.last=None
        self.closed=False
        self.busy=False

    def close(self):
        self.closed=True
        self.http.close()

    def acquire(self,allowed):
        if self.closed or self.busy or self.allowed!=allowed:
            raise RuntimeError("invalid local connection lease")
        self.busy=True
        # Expire idle connections before a new operation. Never retry a GET.
        if self.last is not None and time.monotonic()-self.last>5:
            self.http.close()
        sock=self.http.sock
        if sock is not None:
            readable,_,errors=select.select([sock],[],[sock],0)
            if readable or errors or sock.getpeername()!=allowed[1:]:
                self.close()
                raise RuntimeError("stale or unexpected local connection")
        return self.http

    def release(self):
        if self.closed or not self.busy:
            raise RuntimeError("invalid local connection release")
        self.last=time.monotonic()
        self.busy=False

def strict_get(connection,url,allowed):
    if origin(url)!=allowed:raise ValueError("origin denied")
    u=urlsplit(url)
    target=(u.path or "/")+("?" + u.query if u.query else "")
    if not target.startswith("/") or target.startswith("//") or u.fragment:
        raise ValueError("invalid HTTP target")
    connection.request("GET",target,headers={"Accept-Encoding":"identity"})
    r=connection.getresponse()
    if r.status!=200:raise ValueError("non-200 or redirect denied")
    if (r.getheader("Set-Cookie") is not None or
        r.getheader("Content-Encoding") not in (None,"identity") or
        r.getheader("Transfer-Encoding") is not None):
        raise ValueError("unsupported fixture response metadata")
    media=r.getheader("Content-Type","").split(";",1)[0].strip().lower()
    if media not in ("text/html","application/json","text/plain"):raise ValueError("unsupported fixture media type")
    length=r.getheader("Content-Length")
    if length is None or not length.isdecimal() or int(length)>MAX_RESPONSE:raise ValueError("invalid response length")
    body=r.read(int(length)+1)
    if len(body)!=int(length):raise ValueError("incomplete response")
    return media,body

class OriginProxy:
    """Experimental stateless GET-only loopback proxy. No CONNECT, credentials,
    redirect forwarding or DNS. Not an OS-level network sandbox."""
    def __init__(self,allowed_origin):
        self.allowed=origin(allowed_origin)
        self.lock=threading.Lock()
        self.forwarded=0
        self.failed=0
        owner=self
        class Handler(BaseHTTPRequestHandler):
            protocol_version="HTTP/1.1"
            def setup(self):
                super().setup()
                self.connection.settimeout(3)
                self.connection.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                self.upstream=None
            def finish(self):
                try:
                    if self.upstream is not None:self.upstream.close()
                finally:super().finish()
            def reject(self):
                self.close_connection=True
                self.send_response(502)
                self.send_header("Content-Length","0")
                self.send_header("Connection","close")
                self.end_headers()
            def do_CONNECT(self):
                with owner.lock:owner.failed+=1
                self.reject()
            do_POST=do_PUT=do_PATCH=do_DELETE=do_HEAD=do_OPTIONS=do_CONNECT
            def do_GET(self):
                try:
                    if origin(self.path)!=owner.allowed:raise ValueError("proxy origin denied")
                    if self.headers.get("Host")!=f"127.0.0.1:{owner.allowed[2]}":raise ValueError("proxy Host mismatch")
                    if any(k in self.headers for k in ("Cookie","Authorization","Proxy-Authorization","Range","Transfer-Encoding","Upgrade")):
                        raise ValueError("proxy unsafe request metadata")
                    if self.headers.get("Content-Length","0")!="0":raise ValueError("proxy request body")
                    if self.upstream is None:self.upstream=LowLatencyHTTP(owner.allowed[1],owner.allowed[2],timeout=1.5)
                    media,body=strict_get(self.upstream,self.path,owner.allowed)
                    with owner.lock:owner.forwarded+=1
                    self.send_response(200)
                    self.send_header("Content-Type",media)
                    self.send_header("Cache-Control","no-store")
                    self.send_header("Content-Length",str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                except Exception:
                    if self.upstream is not None:self.upstream.close();self.upstream=None
                    with owner.lock:owner.failed+=1
                    self.reject()
            def log_message(self,*_):pass
        self.server=ThreadingHTTPServer(("127.0.0.1",0),Handler)
        self.server.daemon_threads=True
        self.thread=threading.Thread(target=self.server.serve_forever,kwargs={"poll_interval":.05},daemon=True)
        self.thread.start()
    def config(self):
        return {"server":f"http://127.0.0.1:{self.server.server_port}","bypass":"<-loopback>"}
    def counts(self):
        with self.lock:return self.forwarded,self.failed
    def close(self):
        self.server.shutdown();self.server.server_close();self.thread.join(timeout=1)

class Browser:
    def __init__(self,allowed_origin,transport="playwright",shared_browser=None,shared_proxy=None,stateless=None):
        if transport not in ("playwright","local_http","proxy_http","proxy_direct"):raise ValueError("unknown transport")
        self.allowed=origin(allowed_origin)
        if urlsplit(allowed_origin).path not in ("","/") or urlsplit(allowed_origin).query or urlsplit(allowed_origin).fragment:
            raise ValueError("origin must not contain path, query or fragment")
        self._initialize(transport,shared_browser,shared_proxy)
        if stateless is not None:
            if transport!="local_http" or shared_browser is None or self.allowed!=stateless.allowed:
                raise ValueError("invalid shared stateless HTTP scope")
            self.stateless=stateless
    def _initialize(self,transport,shared_browser,shared_proxy):
        self.stateless=None
        self.transport=transport
        self.connection=None
        self.route_us=[]
        self.pw=None
        self.browser=shared_browser
        self.owns_browser=shared_browser is None
        self.proxy=shared_proxy
        self.owns_proxy=False
        self.context=None
        self.page=None
        self.blocked=[]
        self.bad=False
        self.steps=0
        self.control_pins={}
        self.tabs={}
        self.active_tab="main"
        self.tab_pins={}
        self.closed_tabs=set()
        self.opening_events=None
        self.popup_url=None
    def allowed_url(self,url):
        try:return origin(url)==self.allowed
        except (ValueError,TypeError):return False
    def __enter__(self):
        try:
            if self.owns_browser:
                from playwright.sync_api import sync_playwright
                self.pw=sync_playwright().start()
                if self.transport in ("proxy_http","proxy_direct"):
                    self.proxy=OriginProxy("http://127.0.0.1:"+str(self.allowed[2]));self.owns_proxy=True
                self.browser=self.pw.chromium.launch(headless=True,**({"proxy":self.proxy.config()} if self.proxy else {}))
            if self.transport in ("proxy_http","proxy_direct") and self.proxy is None:raise RuntimeError("missing origin proxy")
            if not self.browser.is_connected() or self.browser.contexts:
                raise RuntimeError("browser not empty or disconnected before context allocation")
            self.context=self.browser.new_context(service_workers="block",accept_downloads=False)
            if self.context.storage_state()!={"cookies":[],"origins":[]}:
                raise RuntimeError("new context is not empty")
            def route(r):
                if self.popup_url is not None and r.request.is_navigation_request() and (
                        r.request.url!=self.popup_url or r.request.method!="GET"):
                    self.bad=True
                    r.abort()
                    return
                if not self.allowed_url(r.request.url):
                    self.blocked.append(r.request.url)
                    r.abort()
                    return
                # Playwright routing alone is insufficient for redirect chains.
                # Fetch only this approved origin, never follow redirects, and
                # deny all 3xx rather than releasing one into Chromium.
                response=None
                started=time.perf_counter_ns()
                try:
                    if self.transport in ("proxy_http","proxy_direct"):
                        # The local proxy independently checks actual wire headers,
                        # exact origin, GET, no redirects, and bounded response.
                        r.continue_();return
                    if self.transport=="local_http":
                        self._local_route(r)
                        return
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
                    self.route_us.append((time.perf_counter_ns()-started)//1000)
            # The experimental direct route avoids a Python round trip for
            # approved-origin traffic; the exact-origin proxy still validates
            # wire requests. All other browser routes remain blocked.
            if self.transport=="proxy_direct":
                self.context.route(lambda url:not self.allowed_url(url),route)
            else:self.context.route("**/*",route)
            # WebSocket traffic is not covered by ordinary request routing.
            def websocket(ws):
                self.blocked.append("websocket")
                ws.close()
            self.context.route_web_socket("**/*",websocket)
            self.page=self.context.new_page()
            self.tabs["main"]=self.page
            self.context.on("page",lambda p:self._unexpected_page(p))
            self.page.on("download",lambda _:self._poison())
            self.page.set_default_timeout(1500)
            self.page.set_default_navigation_timeout(3000)
            return self
        except Exception:
            self.__exit__(None,None,None)
            raise
    def _local_route(self,r):
        """Strict, opt-in fixture-only transport for bounded stateless GETs.

        HTTPConnection connects directly to the validated IPv4 address, not
        through environment proxies or DNS. No redirects, no cookies, no
        credentials, no arbitrary methods. Unsupported responses fail closed.
        """
        req=r.request
        if not self.allowed_url(req.url) or req.method!="GET":
            self.bad=True
            r.abort()
            return
        headers=req.all_headers()
        if any(k in headers for k in ("cookie","authorization","proxy-authorization","range")):
            self.bad=True
            r.abort()
            return
        u=urlsplit(req.url)
        target=(u.path or "/")+("?" + u.query if u.query else "")
        if not target.startswith("/") or target.startswith("//"):
            self.bad=True
            r.abort()
            return
        if self.stateless is not None:
            self.connection=self.stateless.acquire(self.allowed)
        elif self.connection is None:
            self.connection=LowLatencyHTTP(self.allowed[1],self.allowed[2],timeout=1.5)
        # Do not retry a failed request. No response is cached or synthesized.
        self.connection.request("GET",target,headers={"Accept-Encoding":"identity"})
        response=self.connection.getresponse()
        if 300<=response.status<400:
            self.blocked.append("redirect")
            self.connection.close()
            self.connection=None
            r.abort()
            return
        if response.status!=200:
            self.bad=True
            r.abort()
            return
        # This alternate path only supports our controlled stateless fixture.
        if (response.getheader("Set-Cookie") is not None or
            response.getheader("Content-Encoding") not in (None,"identity") or
            response.getheader("Transfer-Encoding") is not None):
            raise ValueError("unsupported fixture response metadata")
        content_type=response.getheader("Content-Type","").split(";",1)[0].strip().lower()
        if content_type not in ("text/html","application/json","text/plain"):
            raise ValueError("unsupported fixture media type")
        length=response.getheader("Content-Length")
        if length is None or not length.isdecimal() or int(length)>MAX_RESPONSE:
            raise ValueError("invalid fixture response length")
        body=response.read(int(length)+1)
        if len(body)!=int(length):raise ValueError("incomplete HTTP response")
        if self.stateless is not None:
            self.stateless.release()
            self.connection=None
        # Preserve real origin and page bytes. The fixture has no session state
        # or other response headers; this transport is not a general browser proxy.
        r.fulfill(status=200,headers={"content-type":content_type,"cache-control":"no-store"},body=body)
    def _poison(self):
        self.bad=True
    def _unexpected_page(self,p):
        if self.opening_events is not None:
            self.opening_events.append(p)
        else:
            self.bad=True
            p.close()

    def _pin_active_tab(self):
        self.tab_pins[self.active_tab]=(self.page.url,self.page.evaluate_handle("document"))

    def _check_saved_tab(self, tab, expected_url):
        from playwright.sync_api import Error as BrowserError
        page=self.tabs.get(tab)
        saved=self.tab_pins.get(tab)
        if page is None or saved is None or page.is_closed() or saved[0]!=expected_url or page.url!=expected_url:
            raise ValueError("inactive tab missing or its document changed")
        try:
            if page.evaluate("old=>old===document",saved[1]):
                return page
        except BrowserError as error:
            raise ValueError("inactive tab missing or its document changed") from error
        raise ValueError("inactive tab missing or its document changed")

    def _take_tab(self, tab, page):
        saved=self.tab_pins.pop(tab,None)
        if saved is not None:
            saved[1].dispose()
        self.page=page
        self.active_tab=tab
        # A prior pin is meaningful only for its original page and document.
        for _,handles in self.control_pins.values():
            for handle in handles:
                handle.dispose()
        self.control_pins.clear()

    def _open_bound_popup(self, action):
        # Scope the initial navigation at the context level, which sees a
        # popup's first request. proxy_direct bypasses that hook for loopback.
        if self.transport not in ("local_http","playwright"):
            raise ValueError("popup requires browser-intercepted transport")
        source=self.page
        node=self.locator(action["id"])
        try:
            self.revalidate(node,action["id"])
            if not node.evaluate("""(el,url)=>el instanceof HTMLAnchorElement &&
                    el.isConnected && el.target==='_blank' && el.relList.contains('noopener') &&
                    !el.hasAttribute('download') && !el.hasAttribute('ping') && el.href===url""",action["url"]):
                raise ValueError("popup requires an exact opener-isolated link")
            self.popup_url=action["url"]
            responses=[]
            def navigation_response(response):
                if response.request.is_navigation_request():
                    responses.append((response.url,response.status,response.request.method))
            self.context.on("response",navigation_response)
            try:
                with source.expect_popup(timeout=1500) as expected:
                    node.click(timeout=1500)
                popup=expected.value
                popup.wait_for_load_state("domcontentloaded",timeout=1500)
                if (popup.url!=action["url"] or popup.title()!=action["expected_title"] or
                        not popup.evaluate("window.opener===null") or len(responses)!=1 or
                        responses[0][0]!=action["url"] or not 200<=responses[0][1]<300 or
                        responses[0][2]!="GET"):
                    raise ValueError("popup destination, title or opener mismatch")
                return popup
            finally:
                self.popup_url=None
                self.context.remove_listener("response",navigation_response)
        finally:
            node.dispose()

    def _tab_step(self, action):
        kind,tab=action["type"],action["tab"]
        if self.page.is_closed() or self.page.url!=action["from"]:
            raise ValueError("active tab scope changed")
        if kind in ("open_tab","open_popup"):
            if tab in self.tabs or tab in self.closed_tabs or len(self.tabs)>=4:
                raise ValueError("tab ID already used or tab capacity exceeded")
            self._pin_active_tab()
            self.opening_events=[]
            try:
                page=self.context.new_page() if kind=="open_tab" else self._open_bound_popup(action)
                if self.opening_events!=[page] or len(self.context.pages)!=len(self.tabs)+1:
                    raise RuntimeError("unexpected page during tab creation")
            finally:
                self.opening_events=None
            page.on("download",lambda _:self._poison())
            page.set_default_timeout(1500)
            page.set_default_navigation_timeout(3000)
            self.tabs[tab]=page
            if kind=="open_tab":
                response=page.goto(action["url"],wait_until="domcontentloaded")
                if (response is None or not response.ok or not self.allowed_url(page.url)
                        or page.url!=action["url"] or page.title()!=action["expected_title"]):
                    raise RuntimeError("tab navigation postcondition failed")
            self._check_saved_tab(self.active_tab,action["from"])
            self._take_tab(tab,page)
        elif kind=="switch_tab":
            if tab==self.active_tab:
                raise ValueError("tab already active")
            page=self._check_saved_tab(tab,action["expected_url"])
            self._pin_active_tab()
            self._check_saved_tab(tab,action["expected_url"])
            self._take_tab(tab,page)
        else:
            if tab!=self.active_tab or tab=="main":
                raise ValueError("only an active secondary tab can close")
            other=action["return_tab"]
            page=self._check_saved_tab(other,action["return_url"])
            old=self.page
            old.close()
            if not old.is_closed():
                raise RuntimeError("tab did not close")
            del self.tabs[tab]
            self.closed_tabs.add(tab)
            self._check_saved_tab(other,action["return_url"])
            self._take_tab(other,page)
        if self.bad or len(self.context.pages)!=len(self.tabs):
            raise RuntimeError("unexpected browser page")
        return {"tab":self.active_tab,"url":self.page.url,"open_tabs":len(self.tabs)}

    def __exit__(self,*exc):
        if self.stateless is not None and (self.bad or self.blocked or self.stateless.busy or any(exc)):
            self.stateless.close()
        if self.connection is not None:
            self.connection.close()
            self.connection=None
        try:
            if self.context:
                self.context.close()
                self.context=None
            if self.browser and self.browser.is_connected() and self.browser.contexts:
                raise RuntimeError("browser context teardown incomplete")
        finally:
            try:
                if self.browser and self.owns_browser:self.browser.close()
            finally:
                try:
                    if self.pw:self.pw.stop()
                finally:
                    if self.owns_proxy and self.proxy:self.proxy.close();self.proxy=None
    @staticmethod
    def json_matches(raw,expected):
        def unique(pairs):
            result=dict(pairs)
            if len(result)!=len(pairs):raise ValueError("duplicate JSON key")
            return result
        canonical=lambda value:json.dumps(value,sort_keys=True,allow_nan=False)
        return canonical(json.loads(raw,object_pairs_hook=unique))==canonical(expected)
    @staticmethod
    def selector(s):
        if not isinstance(s,str):raise ValueError("invalid selector")
        attr,value="data-testid",s
        if s.startswith("dom_id:"):attr,value="id",s[7:]
        elif s.startswith("name:"):attr,value="name",s[5:]
        if not 1<=len(value)<=64 or not all(c.isascii() and (c.isalnum() or c in "-_") for c in value):
            raise ValueError("invalid exact attribute selector")
        return attr,value
    def semantic_locator(self,s):
        import unicodedata
        roles={"button","link","checkbox","radio","textbox","combobox","listbox","heading","status","spinbutton"}
        def check_name(name):
            if not (1<=len(name)<=160 and len(name.encode("utf-8"))<=512 and name.strip()==name and not any(unicodedata.category(c)=="Cc" for c in name)):
                raise ValueError("invalid semantic name")
        if s.startswith("label:"):
            name=s[6:];check_name(name)
            return self.page.get_by_label(name,exact=True)
        if s.startswith("unique_role:"):
            role=s[12:]
            if role not in roles:raise ValueError("unsupported role")
            return self.page.get_by_role(role)
        if s.startswith("role:"):
            role,sep,name=s[5:].partition(":")
            if not sep or role not in roles:raise ValueError("unsupported role")
            check_name(name)
            return self.page.get_by_role(role,name=name,exact=True)
        return None
    def locator(self,s):
        # Only fixed exact attribute, accessible role or label queries.
        # Retain a concrete handle, not an auto-retrying action locator.
        loc=self.semantic_locator(s)
        if loc is not None:
            if loc.count()!=1:raise ValueError("missing or ambiguous semantic target")
            node=loc.element_handle(timeout=1500)
            if node is None:raise ValueError("semantic target disappeared")
            try:self.revalidate(node,s)
            except Exception:node.dispose();raise
            return node
        attr,value=self.selector(s)
        nodes=self.page.query_selector_all('['+attr+'="'+value+'"]')
        if len(nodes)!=1:
            for node in nodes:node.dispose()
            raise ValueError("missing or ambiguous target")
        return nodes[0]
    def revalidate(self,node,s):
        if not self.allowed_url(self.page.url):raise ValueError("page origin denied")
        loc=self.semantic_locator(s)
        if loc is not None:
            # A newly resolved matching node is not authority to act.
            # Require the original live handle AND unique matching query.
            if not loc.evaluate_all("(els, pinned) => els.length === 1 && els[0] === pinned",arg=node):
                raise ValueError("stale or ambiguous semantic target")
        # Keep exact-attribute identity and exclusion checks in the same DOM
        # observation. The separate Playwright visibility oracle still runs.
        exact=None if loc is not None else list(self.selector(s))
        state=node.evaluate("""(el,p) => {
            if (!el.isConnected || el.ownerDocument!==document || el.getRootNode()!==document) return "stale";
            if (p) {
                if (el.getAttribute(p[0])!==p[1]) return "stale";
                let count=0;
                for (const other of document.querySelectorAll("["+p[0]+"]")) {
                    if (other.getAttribute(p[0])===p[1] && ++count>1) return "stale";
                }
                if (count!==1) return "stale";
            }
            if (el.closest('[inert],[aria-hidden="true"]') ||
                ['password','hidden','file'].includes((el.getAttribute('type')||'').toLowerCase())) return "unsafe";
            return "valid";
        }""",exact)
        if state=="stale":raise ValueError("stale or ambiguous DOM target")
        if state!="valid" or not node.is_visible():raise ValueError("unsafe DOM target")
    def observe_page(self):
        # Fixed audited DOM observation, never caller-supplied JS.
        # Only main-document visible controls, no hidden/password/file values,
        # contenteditable contents, cookies, storage, arbitrary HTML or scripts.
        result=self.page.evaluate("""() => {
          const walker=document.createTreeWalker(document.body || document.documentElement,NodeFilter.SHOW_ELEMENT);
          const nodes=[]; let examined=0, omitted=0, el;
          const valid=s=>typeof s==='string' && /^[A-Za-z0-9_-]{1,64}$/.test(s);
          const short=s=>String(s||'').slice(0,160);
          while((el=walker.nextNode())){
            if(++examined>2048){omitted++;break;}
            const tag=el.tagName.toLowerCase(), type=(el.getAttribute('type')||'').toLowerCase();
            if(['password','file','hidden'].includes(type)||el.isContentEditable||el.closest('[inert],[aria-hidden="true"]'))continue;
            if(!['a','button','input','textarea','select','h1','h2','h3','output','p','span','div'].includes(tag))continue;
            if(['p','span','div'].includes(tag)&&el.childElementCount!==0)continue;
            if(!el.getClientRects().length||getComputedStyle(el).visibility!=='visible')continue;
            const attrs=[['dom_id:',el.id],['name:',el.getAttribute('name')],['',el.getAttribute('data-testid')]];
            const selectors=attrs.filter(x=>valid(x[1])).map(x=>x[0]+x[1]);
            const label=el.getAttribute('aria-label')||Array.from(el.labels||[]).slice(0,3).filter(l=>l.getClientRects().length&&getComputedStyle(l).visibility==='visible').map(l=>l.innerText).join(' ')||(['a','button','h1','h2','h3','output','p','span','div'].includes(tag)?el.innerText:'');
            // These are proposals, not verified accessible names. Exact
            // Playwright role/label resolution is checked at action time.
            const name=String(label||'').trim().split(/\\s+/).join(' ');
            const safeName=name.length>0&&name.length<=160&&new TextEncoder().encode(name).length<=512;
            let role='';
            if(tag==='button')role='button';
            else if(tag==='a'&&el.hasAttribute('href'))role='link';
            else if(tag==='textarea')role='textbox';
            else if(tag==='select')role=el.multiple||el.size>1?'listbox':'combobox';
            else if(tag==='output')role='status';
            else if(['h1','h2','h3'].includes(tag))role='heading';
            else if(tag==='input'){
              if(['checkbox','radio'].includes(type))role=type;
              else if(['button','submit','reset'].includes(type))role='button';
              else if(type==='number')role='spinbutton';
              else if(['','text','email','tel','url'].includes(type))role='textbox';
            }
            const declared=el.getAttribute('role');
            if(['button','link','checkbox','radio','textbox','combobox','listbox','heading','status','spinbutton'].includes(declared))role=declared;
            if(safeName&&['input','textarea','select'].includes(tag))selectors.push('label:'+name);
            if(role){
              if(safeName)selectors.push('role:'+role+':'+name);
              selectors.push('unique_role:'+role);
            }
            if(!selectors.length)continue;
            if(nodes.length>=48){omitted++;continue;}
            const item={selectors,tag,type,label:short(name),disabled:el.matches(':disabled')||el.getAttribute('aria-disabled')==='true'};
            if(tag==='input'&&['checkbox','radio'].includes(type))item.checked=el.checked;
            if(tag==='select'){
              item.options=Array.from(el.options).slice(0,12).map(o=>({value:short(o.value),label:short(o.label),selected:o.selected}));
              item.options_truncated=el.options.length>12;
            }
            nodes.push(item);
          }
          return {nodes,examined:Math.min(examined,2048),truncated:omitted>0,omitted,frame_scope:'main_document_only'};
        }""")
        # Observation exposes no reusable permission or uniqueness guarantee.
        result.update(url=self.page.url,title=self.page.title()[:160],
                      authorization="observation_only",selector_uniqueness_verified=False,
                      page_content_is_untrusted=True)
        # Reserve worker response-envelope capacity even for escaped Unicode.
        while len(json.dumps(result,ensure_ascii=True).encode())>32000:
            if not result["nodes"]:raise ValueError("DOM observation exceeds budget")
            result["nodes"].pop();result["omitted"]+=1;result["truncated"]=True
        return result

    def control_pin(self,a,pin,*nodes):
        if pin=="exact":return
        key=json.dumps(a,sort_keys=True)
        for node in nodes:
            if not node.evaluate("""el => el.isConnected && el.ownerDocument===document &&
                !el.closest('form,a,[form],[contenteditable],[autocomplete],[aria-disabled="true"]') &&
                !el.form && !el.disabled && !el.readOnly &&
                !['password','hidden','file','submit','image'].includes(el.type)"""):
                raise ValueError("control ineligible for session input")
        if a["type"]=="fill" and not nodes[0].evaluate("el=>el.tagName==='INPUT' && el.type==='text'"):
            raise ValueError("session fill requires plain text input")
        if pin=="bind":
            self.control_pins[key]=(self.page.url,[n.evaluate_handle("el=>el") for n in nodes])
        elif pin=="reuse":
            url,original=self.control_pins[key]
            if self.page.url!=url or len(nodes)!=len(original) or not all(
                n.evaluate("(el,old)=>el===old && el.isConnected && el.ownerDocument===document",old)
                for n,old in zip(nodes,original)):
                raise ValueError("stale session control")
        else:raise ValueError("invalid pin")

    @contextmanager
    def frame_scope(self, action):
        """Bind an exact local iframe chain and document for one action."""
        def check_parent():
            if self.page.url != action["page_url"] or not self.allowed_url(self.page.url):
                raise ValueError("frame read parent URL changed")

        def check_link(parent, element, rule, child):
            if (child.is_detached() or child.parent_frame != parent or
                child.url != rule["url"] or not self.allowed_url(child.url) or
                element.content_frame() != child or not element.is_visible() or
                not element.evaluate("""(el,id)=>el.isConnected && el.ownerDocument===document &&
                    el.getRootNode()===document && el.tagName==='IFRAME' &&
                    !el.closest('[inert],[aria-hidden="true"]') && el.id===id &&
                    document.querySelectorAll('iframe[id="'+id+'"]').length===1""",rule["id"])):
                raise ValueError("frame read scope changed")

        chain = []
        frame = self.page.main_frame
        with ExitStack() as cleanup:
            def unique(parent, selector, error):
                nodes = parent.query_selector_all(selector)
                for node in nodes:
                    cleanup.callback(node.dispose)
                if len(nodes) != 1:
                    raise ValueError(error)
                return nodes[0]

            check_parent()
            for rule in action["frames"]:
                node = unique(frame, 'iframe[id="'+rule["id"]+'"]', "iframe missing or ambiguous")
                child = node.content_frame()
                if child is None:
                    raise ValueError("iframe detached")
                link = (frame, node, rule, child)
                check_link(*link)
                chain.append(link)
                frame = child
            document = frame.evaluate_handle("document")
            cleanup.callback(document.dispose)

            def recheck():
                check_parent()
                for link in chain:
                    check_link(*link)
                if not frame.evaluate("original=>original===document", document):
                    raise ValueError("nested frame document replaced")

            def target(id):
                return unique(frame, '[id="'+id+'"]', "frame read target missing or ambiguous")

            yield target, recheck

    @staticmethod
    def verify_frame_text(target, id, url, expected):
        if not target.is_visible():
            raise ValueError("frame read target hidden")
        return target.evaluate("""(el,[id,url,expected])=>{
          if(!el.isConnected||el.ownerDocument!==document||el.getRootNode()!==document||location.href!==url ||
             el.id!==id || el.closest('[inert],[aria-hidden="true"],[contenteditable],input,textarea,script,style,iframe') ||
             document.querySelectorAll('[id="'+id+'"]').length!==1)
             throw Error('stale or ineligible frame read target');
          return el.innerText===expected;
        }""",[id,url,expected])

    def read_frame_text(self, action):
        with self.frame_scope(action) as (target, recheck):
            node = target(action["id"])
            recheck()
            start = time.perf_counter_ns()
            matched = self.verify_frame_text(node, action["id"], action["frames"][-1]["url"], action["expected"])
            captured = time.perf_counter_ns()
            recheck()
            if not matched:
                raise RuntimeError("frame text postcondition failed")
            return start, captured

    def click_frame_button(self, action):
        """Click one pinned button and independently verify its witness."""
        with self.frame_scope(action) as (target, recheck):
            button = target(action["id"])
            witness = target(action["verify_id"])
            url = action["frames"][-1]["url"]
            recheck()
            if not self.verify_frame_text(witness, action["verify_id"], url, action["before"]):
                raise ValueError("frame transition witness precondition mismatch")
            if not button.evaluate("""(el,[id,url])=>
                location.href===url && el.isConnected && el.ownerDocument===document &&
                el.getRootNode()===document && el.id===id &&
                document.querySelectorAll('[id="'+id+'"]').length===1 &&
                el.tagName==='BUTTON' && el.getAttribute('type')==='button' && !el.form &&
                !el.closest('a,form,[inert],[aria-hidden="true"],[aria-disabled="true"],[contenteditable]') &&
                !el.matches(':disabled')""",[action["id"],url]):
                raise ValueError("nested frame button is ineligible")
            recheck()
            start = time.perf_counter_ns()
            button.click(timeout=1500)
            dispatched = time.perf_counter_ns()
            recheck()
            if not self.verify_frame_text(target(action["verify_id"]), action["verify_id"], url, action["expected"]):
                raise RuntimeError("frame transition witness postcondition failed")
            recheck()
            return start, dispatched

    def execute(self,action,approve,pin="exact"):
        if self.bad:raise RuntimeError("poisoned session, no replay")
        try:
            return self._execute(action,approve,pin)
        except Exception:
            self.bad=True
            raise
    def _execute(self,a,approve,pin):
        if self.steps>=MAX_STEPS:raise ValueError("step budget exceeded")
        if not isinstance(a,dict):raise ValueError("invalid action")
        kind=a.get("type")
        if pin!="exact" and (pin not in ("bind","reuse") or kind not in ("check","uncheck","fill","drag_transition")):
            raise ValueError("invalid session input contract")
        schemas={"inspect_route":{"type","ids","capability"},"inspect_selectors":{"type","ids"},"inspect_controls":{"type"},"observe":{"type"},"scroll_into_view":{"type","id"},"open":{"type","url"},"finish":{"type"},"navigate":{"type","url","expected_title"},"read":{"type","id","expected"},
                 "fill":{"type","id","value"},"click":{"type","id","verify_id","expected"},
                 "api_get":{"type","url","expected"}, "select":{"type","id","value"},
                 "check":{"type","id"},"uncheck":{"type","id"},
                 "check_key":{"type","id"},"uncheck_key":{"type","id"},
                 "activate":{"type","id","verify_id","expected"},
                 "probe_text":{"type","id","expected"},"probe_value":{"type","id","expected"},
                 "open_tab":{"type","tab","from","url","expected_title"},
                 "open_popup":{"type","tab","from","id","url","expected_title"},
                 "switch_tab":{"type","tab","from","expected_url"},
                 "close_tab":{"type","tab","from","return_tab","return_url"},
                 "read_frame_text":{"type","page_url","frames","id","expected"},
                 "click_frame_button":{"type","page_url","frames","id","verify_id","before","expected"},
                 "drag_transition":{"type","id","destination","verify_id","before","expected"},
                 "spa_transition":{"type","id","verify_id","before","expected","url"},
                 "click_transition":{"type","id","verify_id","before","expected"}}
        if kind not in schemas or set(a)!=schemas[kind]:raise ValueError("unsupported action or fields")
        for k,v in a.items():
            if k=="ids" and kind in ("inspect_selectors","inspect_route"):
                if not isinstance(v,list) or not 1<=len(v)<=3 or not all(isinstance(s,str) for s in v) or len(set(v))!=len(v):
                    raise ValueError("invalid selector inspection")
                for s in v:
                    if self.semantic_locator(s) is None:self.selector(s)
            elif k=="frames" and kind in ("read_frame_text","click_frame_button"):
                if not isinstance(v,list) or not 1<=len(v)<=3:
                    raise ValueError("invalid iframe depth")
                for rule in v:
                    if (not isinstance(rule,dict) or set(rule)!={"id","url"} or
                        not isinstance(rule["id"],str) or not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}",rule["id"]) or
                        not isinstance(rule["url"],str) or len(rule["url"])>2048 or not self.allowed_url(rule["url"])):
                        raise ValueError("invalid iframe scope")
            elif k=="expected" and kind=="api_get":
                if len(json.dumps(v))>MAX_TEXT:raise ValueError("API expectation too large")
            elif not isinstance(v,str) or len(v)>MAX_TEXT:raise ValueError("invalid field")
        if kind in ("read_frame_text","click_frame_button") and (
            self.allowed[:2]!=("http","127.0.0.1") or not self.allowed_url(a["page_url"]) or
            self.page.url!=a["page_url"] or not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}",a["id"])):
            raise ValueError("nested frame read scope denied")
        if kind=="click_frame_button" and (
            not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}",a["verify_id"]) or
            a["verify_id"]==a["id"] or a["before"]==a["expected"]):
            raise ValueError("invalid nested frame button witness")
        if kind in ("open_tab","open_popup","switch_tab","close_tab"):
            if self.allowed[:2]!=("http","127.0.0.1"):
                raise ValueError("tabs require private loopback scope")
            if any(not self.allowed_url(a[key]) for key in ("from","url","expected_url","return_url") if key in a):
                raise ValueError("tab origin denied")
            if any(not re.fullmatch(r"[a-zA-Z0-9_-]{1,32}",a[key]) for key in ("tab","return_tab") if key in a):
                raise ValueError("invalid tab ID")
        if kind=="inspect_route" and (a["capability"] not in ("fill","check","activate","drag","select") or
                len(a["ids"])!={"fill":1,"check":1,"activate":2,"drag":3,"select":1}[a["capability"]]):
            raise ValueError("invalid route capability inspection")
        if "url" in a and not self.allowed_url(a["url"]):raise ValueError("origin denied")
        if kind not in ("navigate","open","api_get","finish") and not self.allowed_url(self.page.url):raise ValueError("page origin denied")
        # Snapshot approved payload so the callback cannot mutate it before dispatch.
        a=json.loads(json.dumps(a))
        if approve(json.loads(json.dumps(a))) is not True:raise PermissionError("action denied")
        self.steps+=1
        from time import perf_counter_ns
        overall=perf_counter_ns()
        start=overall
        route_start=len(self.route_us)
        proxy_start=self.proxy.counts() if self.proxy else None
        details={}
        if kind=="inspect_controls":
            # Fixed semantic inspection; never execute model-generated JS.
            # Refuse incomplete oversized inventories. No current input values.
            controls=self.page.evaluate(r"""() => {
              const all=Array.from(document.querySelectorAll('[id],[name],[data-testid]'));
              if(all.length>256)throw Error('control discovery budget');
              const result=[];
              const visible=e=>e.getClientRects().length>0&&getComputedStyle(e).visibility==='visible'&&!e.closest('[hidden],[inert],[aria-hidden="true"]');
              const safe=s=>typeof s==='string'&&/^[A-Za-z0-9_-]{1,64}$/.test(s);
              const clean=s=>String(s||'').replace(/[\x00-\x1f\x7f]/g,' ').trim();
              for(const e of all){
                if(!visible(e)||e.disabled||e.closest('[contenteditable="false"]'))continue;
                const tag=e.tagName.toLowerCase(),typ=(e.getAttribute('type')||'').toLowerCase();
                if(['password','hidden','file'].includes(typ)||['script','style','meta','link','iframe','object','embed'].includes(tag))continue;
                let selector=null;
                for(const [attr,prefix] of [['id','dom_id:'],['name','name:'],['data-testid','']]){
                  const v=e.getAttribute(attr);
                  if(safe(v)&&all.filter(n=>n.getAttribute(attr)===v).length===1){selector=prefix+v;break;}
                }
                if(selector===null)continue;
                let kind=null,options=[],text='',checked=null;
                if(tag==='input'&&typ==='checkbox'){kind='checkbox';checked=e.checked;}
                else if(tag==='select'&&!e.multiple){
                  kind='select';options=Array.from(e.options).filter(o=>!o.disabled).map(o=>o.value);
                  if(options.length>32||options.some(v=>v.length>256))throw Error('option budget');
                }
                else if((tag==='textarea'||tag==='input'&&['','text','search','number','email','tel','url'].includes(typ))&&!e.readOnly){kind='edit';}
                else if(['p','span','div','h1','h2','h3','h4','td','th','output',
                         'main','article','section','aside','header','footer','label','li','summary'].includes(tag)&&
                         e.children.length===0&&!e.isContentEditable){
                  kind='text';text=e.innerText;if(text.length>512)continue;
                }
                if(!kind)continue;
                const label=clean(e.getAttribute('aria-label')||Array.from(e.labels||[]).map(l=>l.innerText).join(' ')||e.getAttribute('placeholder')||e.getAttribute('title')||'').slice(0,256);
                result.push({selector,kind,label,text,options,checked});
                if(result.length>64)throw Error('control inventory budget');
              }
              return result;
            }""")
            details["controls"]=controls
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
        elif kind=="inspect_route":
            counts=[]
            for selector in a["ids"]:
                loc=self.semantic_locator(selector)
                if loc is None:
                    attr,value=self.selector(selector)
                    loc=self.page.locator('['+attr+'="'+value+'"]')
                counts.append(min(2,loc.count()))
            status="blocked"
            if 2 not in counts:
                if counts[0]==0:status="missing"
                elif all(n==1 for n in counts):
                    nodes=[]
                    try:
                        for selector in a["ids"]:
                            node=self.locator(selector)
                            nodes.append(node)
                            self.revalidate(node,selector)
                        node=nodes[0];cap=a["capability"]
                        distinct=all(not n.evaluate("(el, other) => el === other",m)
                                     for i,n in enumerate(nodes) for m in nodes[:i])
                        if not distinct or not node.is_enabled() or not node.is_visible():status="blocked"
                        elif cap=="check":
                            status="ready" if node.evaluate("(el)=>el.tagName==='INPUT' && el.type==='checkbox'") else "unsupported"
                        elif cap=="fill":
                            status="ready" if node.is_editable() and (node.get_attribute("type") or "").lower() not in ("password","hidden","file") else "blocked"
                        elif cap=="select":
                            status="ready" if node.evaluate("(el)=>el.tagName==='SELECT' && !el.multiple") else "unsupported"
                        elif cap=="activate":
                            status="ready" if node.get_attribute("type")=="button" else "blocked"
                        else:
                            eligible=node.evaluate("""(el,p)=>{
                                const [dest,witness]=p;
                                return el.draggable&&!el.contains(dest)&&!dest.contains(el)&&
                                  [el,dest,witness].every(n=>n.isConnected&&n.ownerDocument===document&&
                                    !n.closest('a,form,input,textarea,[contenteditable]'));
                            }""",nodes[1:])
                            status="ready" if eligible else "blocked"
                        for node,selector in zip(nodes,a["ids"]):self.revalidate(node,selector)
                    finally:
                        for node in nodes:node.dispose()
            details={"counts":counts,"capability_status":status,"input_dispatched":False}
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
        elif kind=="inspect_selectors":
            counts=[]
            for s in a["ids"]:
                if not self.allowed_url(self.page.url):raise ValueError("page origin denied")
                loc=self.semantic_locator(s)
                if loc is None:
                    attr,value=self.selector(s)
                    loc=self.page.locator('['+attr+'="'+value+'"]')
                counts.append(min(2,loc.count()))
            details["counts"]=counts
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
        elif kind=="observe":
            details=self.observe_page();dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
        elif kind=="finish":
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            details={"authorization":"observation_only","task_outcome_verified":False}
        elif kind in ("navigate","open"):
            response=self.page.goto(a["url"],wait_until="domcontentloaded")
            if response is None or not response.ok or not self.allowed_url(self.page.url) or self.page.url!=a["url"]:raise RuntimeError("navigation failed")
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            if self.proxy and self.proxy.counts()[0]<=proxy_start[0]:raise RuntimeError("navigation bypassed origin proxy")
            if kind=="navigate" and self.page.title()!=a["expected_title"]:raise RuntimeError("title postcondition failed")
            if kind=="open":details={"url":self.page.url,"title":self.page.title()[:160],"authorization":"observation_only","task_outcome_verified":False}
        elif kind in ("open_tab","open_popup","switch_tab","close_tab"):
            details=self._tab_step(a)
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
        elif kind=="scroll_into_view":
            node=self.locator(a["id"])
            try:
                self.revalidate(node,a["id"])
                start=perf_counter_ns()
                node.scroll_into_view_if_needed()
                dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
                self.revalidate(node,a["id"])
                if not node.evaluate("""el => new Promise(resolve=>{
                    const observer=new IntersectionObserver(([entry])=>{
                        observer.disconnect(); resolve(entry.intersectionRatio>0);
                    });
                    observer.observe(el);
                    setTimeout(()=>{observer.disconnect();resolve(false)},750);
                })"""):raise RuntimeError("target outside viewport")
            finally:node.dispose()
        elif kind in ("read_frame_text","click_frame_button"):
            mutates=kind=="click_frame_button"
            start,dispatch_end=(self.click_frame_button(a) if mutates else self.read_frame_text(a))
            dispatch=dispatch_end-start
            details={"frame_depth":len(a["frames"]),"input_dispatched":mutates,
                     "additional_action_authorized":False}
        elif kind in ("read","probe_text"):
            loc=self.locator(a["id"]);start=perf_counter_ns()
            if (loc.get_attribute("type") or "").lower() in ("password","hidden","file") or not loc.is_visible():raise ValueError("unsafe read target")
            self.revalidate(loc,a["id"])
            start=perf_counter_ns();actual=loc.inner_text();dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"])
            if kind=="probe_text":details={"matched":actual==a["expected"],"task_outcome_verified":False}
            elif actual!=a["expected"]:raise RuntimeError("text postcondition failed")
        elif kind=="probe_value":
            loc=self.locator(a["id"])
            self.revalidate(loc,a["id"])
            if not loc.is_visible() or not loc.is_enabled():raise ValueError("unsafe value probe")
            start=perf_counter_ns()
            matched=loc.evaluate("""(el, expected) => {
                const allowed = el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' && !el.multiple ||
                    el.tagName === 'INPUT' && ['text','search','number','email','tel','url'].includes(el.type);
                if (!allowed || el.readOnly || /password|one-time-code|cc-/.test(el.autocomplete || ''))
                    throw Error('unsupported value probe');
                return el.value === expected;
            }""",a["expected"])
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"])
            details={"matched":matched,"input_dispatched":False,"task_outcome_verified":False}
        elif kind=="fill":
            loc=self.locator(a["id"])
            # Refuse password, hidden, disabled or non-editable elements.
            if (loc.get_attribute("type") or "").lower() in ("password","hidden","file") or not loc.is_visible() or not loc.is_editable():raise ValueError("unsafe fill target")
            self.revalidate(loc,a["id"])
            self.control_pin(a,pin,loc)
            start=perf_counter_ns();loc.fill(a["value"]);dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"])
            if loc.input_value()!=a["value"]:raise RuntimeError("fill readback failed")
        elif kind in ("check","uncheck","check_key","uncheck_key"):
            loc=self.locator(a["id"])
            if loc.get_attribute("type")!="checkbox" or not loc.is_visible() or not loc.is_enabled():raise ValueError("unsafe checkbox")
            target=kind in ("check","check_key")
            if loc.is_checked()==target:raise ValueError("checkbox postcondition already true")
            self.revalidate(loc,a["id"])
            self.control_pin(a,pin,loc)
            start=perf_counter_ns()
            if kind.endswith("_key"):loc.press("Space")
            else:loc.set_checked(target)
            dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"])
            if loc.is_checked()!=target:raise RuntimeError("checkbox readback failed")
        elif kind=="select":
            loc=self.locator(a["id"])
            if not loc.is_visible() or not loc.is_enabled():raise ValueError("unsafe select control")
            self.revalidate(loc,a["id"])
            if not loc.evaluate("""(el,value)=>el.tagName==='SELECT'&&!el.multiple&&
                Array.from(el.options).filter(o=>o.value===value&&!o.disabled&&!o.closest('optgroup[disabled]')).length===1&&
                Array.from(el.options).filter(o=>o.value===value).length===1""",a["value"]):
                raise ValueError("select option absent, disabled or ambiguous")
            start=perf_counter_ns();actual=loc.select_option(value=a["value"]);dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"])
            if actual!=[a["value"]] or loc.input_value()!=a["value"]:raise RuntimeError("select readback failed")
        elif kind in ("click_transition","drag_transition","spa_transition"):
            # Explicit outcome contract. Resolve exact original target and
            # witness before the only mutation. The witness may be replaced
            # after dispatch, but must remain unique in the same document.
            if a["before"]==a["expected"]:raise ValueError("unchanged transition")
            loc=self.locator(a["id"]);verify=self.locator(a["verify_id"])
            doc=self.page.evaluate_handle("document")
            before_url=self.page.url
            def scope():
                if self.page.url!=before_url or not self.allowed_url(self.page.url) or not self.page.evaluate("(d) => d === document",doc):
                    raise RuntimeError("transition document changed")
            def witness(node,expected):
                scope();self.revalidate(node,a["verify_id"])
                if node.inner_text()!=expected:raise ValueError("transition witness precondition mismatch")
                self.revalidate(node,a["verify_id"])
            try:
                witness(verify,a["before"])
                self.revalidate(loc,a["id"])
                if not loc.is_enabled():raise ValueError("disabled transition target")
                scope();witness(verify,a["before"]);self.revalidate(loc,a["id"])
                start=perf_counter_ns()
                if kind in ("click_transition","spa_transition"):
                    if loc.evaluate("(el,w) => el===w",verify):raise ValueError("aliased witness")
                    if kind=="spa_transition" and before_url==a["url"]:raise ValueError("unchanged SPA URL")
                    loc.click()
                else:
                    # HTML5 only. No global mouse or automatic replay.
                    dst=self.locator(a["destination"])
                    try:
                        self.control_pin(a,pin,loc,dst,verify)
                        transfer=self.page.evaluate_handle("new DataTransfer()")
                        try:
                            for node,event in ((loc,"dragstart"),(dst,"dragenter"),(dst,"dragover"),(dst,"drop"),(loc,"dragend")):
                                scope()
                                if event in ("dragstart","drop"):witness(verify,a["before"])
                                for item,key in ((loc,"id"),(dst,"destination"),(verify,"verify_id")):
                                    self.revalidate(item,a[key])
                                accepted=node.evaluate("""(el,p) => {
                                    const [source,dest,witness,type,transfer]=p;
                                    if(new Set([source,dest,witness]).size!==3 || !source.draggable ||
                                       // A successful drop may have moved the exact pinned
                                       // source into the pinned destination before dragend.
                                       source.contains(dest) || (dest.contains(source) && type!=="dragend") ||
                                       [source,dest,witness].some(n=>!n.isConnected || n.ownerDocument!==document ||
                                         n.closest('a,form,input,textarea,[contenteditable]')))
                                        throw Error('unsafe drag endpoints');
                                    return !el.dispatchEvent(new DragEvent(type,{bubbles:true,cancelable:true,dataTransfer:transfer}));
                                }""",[loc,dst,verify,event,transfer])
                                if (event=="dragstart" and accepted) or (event=="dragover" and not accepted):
                                    raise RuntimeError("drag refused, no replay")
                        finally:transfer.dispose()
                    finally:dst.dispose()
                dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
                if kind=="spa_transition":
                    self.page.wait_for_url(lambda url:url==a["url"],timeout=1000)
                    before_url=a["url"]
                scope()
                # Wait for an asynchronous same-document witness. Never retry input.
                if self.semantic_locator(a["verify_id"]) is None:
                    attr,value=self.selector(a["verify_id"])
                    self.page.evaluate("""([attr,value,before,expected])=>new Promise((resolve,reject)=>{
                        const observer=new MutationObserver(check);
                        const timer=setTimeout(()=>finish("transition timed out"),1000);
                        function finish(error){
                            clearTimeout(timer);observer.disconnect();
                            if(error)reject(new Error(error));else resolve(true);
                        }
                        function check(){
                            const matches=document.querySelectorAll('['+attr+'="'+value+'"]');
                            if(matches.length>1)return finish("ambiguous transition witness");
                            if(!matches.length)return;
                            const actual=matches[0].innerText;
                            if(actual===expected)return finish();
                            if(actual!==before)return finish("unexpected transition witness");
                        }
                        observer.observe(document,{childList:true,subtree:true,characterData:true,attributes:true});
                        check();
                    })""",[attr,value,a["before"],a["expected"]])
                after=self.locator(a["verify_id"])
                try:
                    self.revalidate(after,a["verify_id"])
                    if after.inner_text()!=a["expected"]:raise RuntimeError("transition outcome uncertain")
                    self.revalidate(after,a["verify_id"]);scope()
                    again=self.locator(a["verify_id"])
                    try:
                        if not again.evaluate("(el, pinned) => el === pinned",after):raise RuntimeError("transition witness changed")
                        self.revalidate(again,a["verify_id"])
                        if again.inner_text()!=a["expected"]:raise RuntimeError("transition outcome changed")
                        scope()
                    finally:again.dispose()
                finally:after.dispose()
                details={"scope_state_verified":True,"same_action_node_after_dispatch_required":False,"additional_action_authorized":False}
            finally:
                doc.dispose();loc.dispose();verify.dispose()
        elif kind in ("click","activate"):
            loc=self.locator(a["id"]);verify=self.locator(a["verify_id"])
            self.revalidate(loc,a["id"]);self.revalidate(verify,a["verify_id"])
            if loc.evaluate("(el, witness) => el === witness",verify):raise ValueError("activation witness aliases action target")
            if not loc.is_enabled():raise ValueError("disabled activation target")
            if verify.inner_text()==a["expected"]:raise ValueError("postcondition already true")
            if kind=="activate":
                if loc.get_attribute("type")!="button" or not loc.is_visible() or not loc.is_enabled():raise ValueError("keyboard activation requires an explicit visible enabled button")
                start=perf_counter_ns();loc.press("Enter");dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            else:
                start=perf_counter_ns();loc.click();dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
            self.revalidate(loc,a["id"]);self.revalidate(verify,a["verify_id"])
            if verify.inner_text()!=a["expected"]:raise RuntimeError("click postcondition failed")
        else:
            # APIRequestContext does not use browser routing; require exact origin
            # again and disable redirects explicitly. No headers or credentials.
            if not self.allowed_url(a["url"]):raise ValueError("API origin denied")
            if self.transport in ("proxy_http","proxy_direct"):
                if self.connection is None:self.connection=LowLatencyHTTP(self.allowed[1],self.allowed[2],timeout=1.5)
                media,raw=strict_get(self.connection,a["url"],self.allowed)
                dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
                if media!="application/json" or not self.json_matches(raw,a["expected"]):raise RuntimeError("API postcondition failed")
            else:
                r=self.context.request.get(a["url"],max_redirects=0,timeout=1500)
                dispatch_end=perf_counter_ns();dispatch=dispatch_end-start
                try:
                    if not r.ok or not self.allowed_url(r.url):raise RuntimeError("API failed or redirected")
                    raw=r.body()
                    if len(raw)>MAX_RESPONSE or not self.json_matches(raw,a["expected"]):raise RuntimeError("API postcondition failed")
                finally:r.dispose()
        if self.proxy and self.proxy.counts()[1]!=proxy_start[1]:raise RuntimeError("origin proxy denied traffic during action")
        if self.bad or (kind not in ("api_get","finish") and not self.allowed_url(self.page.url)):raise RuntimeError("unexpected page or origin")
        finished=perf_counter_ns()
        return {"verified":True,"type":kind,"prepare_us":(dispatch_end-dispatch-overall)//1000,"verify_us":(finished-dispatch_end)//1000,"dispatch_us":dispatch//1000,"verified_us":(finished-overall)//1000,"route_us":sum(self.route_us[route_start:]),**details}
