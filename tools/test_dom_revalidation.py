"""Read-only Chromium integration test of exact-attribute identity and exclusion."""
import http.server
import json
import statistics
import threading
import time
from g3_browser import Browser


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body=b'<title>Test</title><section><input type="text" id="draft"></section>'
        self.send_response(200)
        self.send_header("Content-Type","text/html")
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self,*args):
        pass


def main():
    if not __debug__:
        raise SystemExit("Enable assertions")
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server:
        thread=threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            origin=f"http://127.0.0.1:{server.server_port}"
            with Browser(origin) as browser:
                browser.page.goto(origin+"/")
                selector="dom_id:draft"
                node=browser.locator(selector)
                samples=[]
                for _ in range(32):
                    start=time.perf_counter_ns()
                    browser.revalidate(node,selector)
                    samples.append((time.perf_counter_ns()-start)/1000)

                def refused():
                    try:
                        browser.revalidate(node,selector)
                    except ValueError:
                        return
                    raise AssertionError("unsafe or changed target was accepted")

                for attr,value in [("type","PASSWORD"),("type","hidden"),("type","file"),
                                   ("aria-hidden","true"),("inert",""),("style","display:none")]:
                    node.evaluate("(el,p)=>el.setAttribute(p[0],p[1])",[attr,value])
                    refused()
                    node.evaluate("(el,k)=>el.removeAttribute(k)",attr)
                    browser.revalidate(node,selector)
                node.evaluate("el=>el.after(el.cloneNode())")
                refused()
                node.evaluate("el=>el.nextSibling.remove()")
                browser.revalidate(node,selector)
                node.evaluate("el=>el.replaceWith(el.cloneNode())")
                refused()
                print(json.dumps(dict(refusals=8,median_us=statistics.median(samples),samples_us=samples)))
        finally:
            server.shutdown()
            thread.join()


if __name__=="__main__":
    main()
