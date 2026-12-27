"""Development tests. Public network access requires an explicit environment flag."""
from io import BytesIO
import os
import json
import unittest
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from g3_public_session import PublicSession, Browser
from g3_https_origin import MAX_BODY, MAX_RESEARCH_DOCUMENT, bounded_body


def approve(_):
    return True


class Tests(unittest.TestCase):
    def test_scope(self):
        for url in ("https://127.0.0.1/", "http://example.com/", "https://example.com@other.com/"):
            with self.assertRaises(ValueError):
                PublicSession([url], approve)
        with self.assertRaises(PermissionError):
            PublicSession(["https://example.com/"], lambda _: False)
        session = PublicSession(["https://example.com/"], approve)
        with self.assertRaises(PermissionError):
            session._get("https://example.com/private")

    def test_large_research_document_preserves_other_transport_limits(self):
        class Response(BytesIO):
            status = 200
            chunked = False

            def getheaders(self):
                return [("Content-Type", "text/html"), ("Content-Length", str(len(self.getbuffer())))]

        html = b"x" * (MAX_BODY + 1)
        with self.assertRaises(ValueError):
            bounded_body(Response(html))
        self.assertEqual(bounded_body(Response(html), research_document=True), ("text/html", html))
        with self.assertRaises(ValueError):
            bounded_body(Response(b"x" * (MAX_RESEARCH_DOCUMENT + 1)), research_document=True)
        with self.assertRaises(ValueError):
            PublicSession(["https://example.com/"], approve, posts=["https://example.com/"], research_only=True)

    def test_api_types(self):
        self.assertFalse(Browser.json_matches('{"n":true}', {"n": 1}))
        with self.assertRaises(ValueError):
            Browser.json_matches('{"n":0,"n":1}', {"n": 1})

    def test_dynamic(self):
        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                body = b"""<!DOCTYPE html><title>Editor</title>
                  <button type=button onclick="document.querySelector('dialog').showModal();document.querySelector('#mode').textContent='Editing'">Edit</button>
                  <p id=mode>View</p><dialog><label>Note<input></label><button type=button id=save
                    onclick="this.closest('dialog').close();history.pushState({},'', '/saved');
                    setTimeout(()=>document.querySelector('output').textContent='Saved',150)">Save</button></dialog>
                  <div id=source draggable=true>Alpha</div>
                  <div id=dest ondragover="event.preventDefault()"
                     ondrop="this.append(document.getElementById('source'));document.querySelector('#mode').textContent='Moved'">Beta</div>
                  <div style="height:3000px"></div><output id=state>Ready</output>"""
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(body)
        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            origin = "http://127.0.0.1:" + str(server.server_port)
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                with Browser(origin, transport="local_http") as b:
                    def act(kind, **fields):
                        print(json.dumps(b.execute(dict(type=kind, **fields), approve)))
                    act("navigate", url=origin+"/", expected_title="Editor")
                    act("scroll_into_view", id="dom_id:state")
                    self.assertGreater(b.page.evaluate("scrollY"), 0)
                    act("click_transition", id="role:button:Edit", verify_id="dom_id:mode",
                        before="View", expected="Editing")
                    act("fill", id="label:Note", value="Hello")
                    act("spa_transition", id="dom_id:save", verify_id="dom_id:state",
                        before="Ready", expected="Saved", url=origin+"/saved")
                    self.assertEqual(b.page.url, origin+"/saved")
                    self.assertEqual(b.page.locator("output").inner_text(), "Saved")
                    self.assertFalse(b.page.locator("dialog").is_visible())
                    act("drag_transition", id="dom_id:source", destination="dom_id:dest",
                        verify_id="dom_id:mode", before="Editing", expected="Moved")
                    self.assertEqual(b.page.locator("#dest > #source").inner_text(), "Alpha")
            finally:
                server.shutdown()

    @unittest.skipUnless(os.getenv("OPENDIVE_PUBLIC_SMOKE") == "1", "opt-in public network")
    def test_public(self):
        urls = ["https://www.selenium.dev/selenium/web/web-form.html", "https://the-internet.herokuapp.com/dropdown",
                "https://jsonplaceholder.typicode.com/todos/1"]
        with PublicSession(urls, approve) as b:
            def act(kind, **fields):
                print(json.dumps(b.execute(dict(type=kind, **fields), approve)), flush=True)
            act("navigate", url=urls[0], expected_title="Web form")
            act("read", id="role:heading:Web form", expected="Web form")
            act("fill", id="name:my-text", value="OpenDive synthetic")
            self.assertEqual(b.page.locator('[name=my-text]').input_value(), "OpenDive synthetic")
            act("open", url=urls[1])
            act("select", id="dom_id:dropdown", value="2")
            self.assertEqual(b.page.locator("option:checked").inner_text(), "Option 2")
            act("api_get", url=urls[2], expected={"userId":1, "id":1,
                "title":"delectus aut autem", "completed":False})


if __name__ == "__main__":
    unittest.main()
