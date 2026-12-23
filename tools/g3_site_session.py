"""One anonymous, disposable session on one approved public HTTPS site.

Chromium speaks to the site itself, so ordinary sites work, but only through a
gate on this machine. The gate resolves each name once and connects to that
public address, so neither a page nor a DNS answer can reach a private network.
Documents stay on the approved origin. Other hosts may only supply passive page
assets. The session starts without cookies, sign-ins or stored data, never
types into password or payment fields, and is discarded at the end.
"""
import ipaddress
import re
import select
import socket
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

try:
    Browser
except NameError:
    from g3_browser import Browser

ASSETS = {"script", "stylesheet", "image", "font", "media"}
MAX_CONNECTIONS = 512


def site_host(url):
    """The host of an ordinary public HTTPS address, or an error."""
    if not isinstance(url, str) or len(url) > 2048 or any(ord(c) < 33 or ord(c) > 126 for c in url) or "\\" in url:
        raise ValueError("invalid public address")
    parts = urlsplit(url)
    host = parts.hostname or ""
    if (parts.scheme != "https" or parts.netloc != host or len(host) > 253 or "." not in host
            or not all(re.fullmatch(r"[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?", label) for label in host.split("."))
            or host.rsplit(".", 1)[1].isdigit()):
        raise ValueError("a public site needs a plain https:// name")
    return host


def family(host):
    """Hosts run as one site: example.org and api.example.org."""
    labels = host.split(".")
    keep = 3 if len(labels) > 2 and len(labels[-1]) == 2 and len(labels[-2]) <= 3 else 2
    return ".".join(labels[-keep:])


def public_address(host):
    """Resolve once. Refuse the name if any answer is not a public address."""
    found = {entry[4][0] for entry in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)}
    if not found or not all(ipaddress.ip_address(address).is_global for address in found):
        raise PermissionError("not a public address")
    return sorted(found, key=lambda address: (":" in address, address))[0]


class Gate:
    """CONNECT-only proxy on loopback. TLS stays end to end with the site."""

    def __init__(self, resolve=public_address):
        self.hosts = set()
        self.lock = threading.Lock()
        self.refused = 0
        self.opened = 0
        gate = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def refuse(self):
                with gate.lock:
                    gate.refused += 1
                self.close_connection = True
                self.send_error(403)

            do_GET = do_POST = do_PUT = do_DELETE = do_HEAD = do_OPTIONS = do_PATCH = refuse

            def do_CONNECT(self):
                host, _, port = self.path.rpartition(":")
                with gate.lock:
                    allowed = host in gate.hosts and port == "443" and gate.opened < MAX_CONNECTIONS
                    gate.opened += allowed
                if not allowed:
                    return self.refuse()
                try:
                    upstream = gate.connect(resolve(host))
                except (OSError, PermissionError, ValueError):
                    return self.refuse()
                with upstream:
                    self.connection.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
                    self.close_connection = True
                    pair = {self.connection: upstream, upstream: self.connection}
                    try:
                        while True:
                            ready, _, failed = select.select(list(pair), [], list(pair), 60)
                            if failed or not ready:
                                return
                            for source in ready:
                                data = source.recv(65536)
                                if not data:
                                    return
                                pair[source].sendall(data)
                    except OSError:
                        return

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": .05}, daemon=True).start()

    @staticmethod
    def connect(address):
        return socket.create_connection((address, 443), timeout=10)

    def allow(self, host):
        with self.lock:
            self.hosts.add(host)

    def config(self):
        return {"server": f"http://127.0.0.1:{self.server.server_port}", "bypass": "<-loopback>"}

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class SiteSession(Browser):
    def __init__(self, site, shared_browser, gate, ignore_https_errors=False):
        self.host = site_host(site + "/")
        self.gate = gate
        self.ignore_https_errors = ignore_https_errors
        self.gate.allow(self.host)
        self._initialize("site", shared_browser, None)
        # Loopback-only actions check this and stay unavailable here.
        self.allowed = ("https", self.host, 443)

    @staticmethod
    def launch(playwright, gate, sandbox=True, headless=True):
        return playwright.chromium.launch(headless=headless, chromium_sandbox=sandbox, proxy=gate.config(), args=[
            "--disable-background-networking", "--disable-quic", "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp"])

    def allowed_url(self, url):
        try:
            return site_host(url) == self.host
        except (ValueError, TypeError):
            return False

    def _permitted(self, request):
        try:
            host = site_host(request.url.split("#", 1)[0])
        except ValueError:
            return None
        if request.resource_type == "document" or request.is_navigation_request():
            return host if host == self.host else None
        if host == self.host or family(host) == family(self.host):
            return host
        return host if request.method == "GET" and request.resource_type in ASSETS else None

    def __enter__(self):
        try:
            self.context = self.browser.new_context(service_workers="block", accept_downloads=False,
                                                    ignore_https_errors=self.ignore_https_errors)

            def route(r):
                if r.request.url.startswith(("data:", "blob:")):
                    return r.continue_()
                host = self._permitted(r.request)
                if host is None:
                    self.blocked.append(r.request.resource_type)
                    return r.abort()
                self.gate.allow(host)
                r.continue_()
            self.context.route("**/*", route)
            # Never connected to a server, so nothing is sent or received.
            self.context.route_web_socket("**/*", lambda _: None)
            self._watch(self.context)
            self.page = self.context.new_page()
            self.tabs["main"] = self.page
            self.context.on("page", lambda page: self._unexpected_page(page))
            self.page.on("download", lambda _: self._poison())
            self.page.set_default_timeout(5000)
            self.page.set_default_navigation_timeout(12000)
            return self
        except Exception:
            self.__exit__(None, None, None)
            raise

    def _execute(self, action, approve, pin):
        if not isinstance(action, dict) or action.get("type") not in {"navigate", "inspect_controls", "observe", "read", "probe_text", "probe_value",
                                                                      "fill", "select", "check", "uncheck", "press", "settle", "scroll_into_view", "finish"}:
            raise ValueError("action unavailable on a public site")
        return super()._execute(action, approve, pin)
