"""Isolated development checks for the shared stateless loopback lease."""
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from playwright.sync_api import sync_playwright
from g3_browser import Browser, StatelessLoopback, origin


class Fixture(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.received.append((self.path, self.client_address, tuple(self.headers.keys())))
        body = b'<title>First</title><script>if(localStorage.getItem("task"))document.title="Leaked";localStorage.setItem("task","1")</script>'
        self.send_response(302 if self.path == "/redirect" else 200)
        if self.path == "/redirect":
            self.send_header("Location", "/unapproved")
        if self.path == "/cookie":
            self.send_header("Set-Cookie", "development=1")
        if self.path == "/incomplete":
            self.close_connection = True
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body) + int(self.close_connection)))
        self.end_headers()
        self.wfile.write(body)


class LoopbackLease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
        cls.server.received = []
        cls.base = f"http://127.0.0.1:{cls.server.server_port}"
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.pw = sync_playwright().start()
        cls.browser = cls.pw.chromium.launch(headless=True)

    @classmethod
    def tearDownClass(cls):
        cls.browser.close()
        cls.pw.stop()
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join(timeout=5)

    def setUp(self):
        self.server.received.clear()
        self.pool = StatelessLoopback(self.base)
        self.addCleanup(self.pool.close)

    def session(self):
        return Browser(self.base, transport="local_http", shared_browser=self.browser,
                       stateless=self.pool)

    def visit(self, session, path):
        session.execute(dict(type="navigate", url=self.base + path, expected_title="First"),
                        lambda _: True)

    def test_same_connection_fresh_contexts(self):
        for path in ("/one", "/two"):
            with self.session() as s:
                self.visit(s, path)
            self.assertFalse(self.browser.contexts)
        requests = self.server.received
        self.assertEqual([r[0] for r in requests], ["/one", "/two"])
        self.assertEqual(requests[0][1], requests[1][1])
        for _, _, headers in requests:
            self.assertEqual(set(headers), {"Host", "Accept-Encoding"})

    def test_lease_scope_and_concurrency(self):
        with self.assertRaises(ValueError):
            StatelessLoopback("http://192.0.2.1:8080")
        with self.assertRaises(RuntimeError):
            self.pool.acquire(("http", "127.0.0.1", 0))
        self.pool.acquire(origin(self.base))
        with self.assertRaises(RuntimeError):
            self.pool.acquire(origin(self.base))
        self.pool.close()
        with self.assertRaises(RuntimeError):
            self.pool.acquire(origin(self.base))
        self.assertFalse(self.server.received)

    def refused(self, path):
        with self.session() as s:
            with self.assertRaises(Exception):
                self.visit(s, path)
            self.assertTrue(s.bad)
            with self.assertRaisesRegex(RuntimeError, "poisoned"):
                self.visit(s, "/retry")
        self.assertTrue(self.pool.closed)
        self.assertEqual([r[0] for r in self.server.received], [path])

    def test_redirect_not_followed(self):
        self.refused("/redirect")

    def test_cookie_rejected(self):
        self.refused("/cookie")

    def test_short_response_not_retried(self):
        self.refused("/incomplete")


if __name__ == "__main__":
    unittest.main(verbosity=2)
