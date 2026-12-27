"""Development tests for signed-off public GET grants and POST uncertainty."""
import json
import os
import subprocess
import sys
import unittest
from unittest.mock import patch
from pathlib import Path
from g3_public_session import PublicSession

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

URLS=["https://www.selenium.dev/selenium/web/web-form.html",
      "https://the-internet.herokuapp.com/dropdown",
      "https://jsonplaceholder.typicode.com/todos/1"]
ACTIONS=[dict(type="navigate",url=URLS[0],expected_title="Web form"),
         dict(type="read",id="role:heading:Web form",expected="Web form"),
         dict(type="fill",id="name:my-text",value="OpenDive synthetic"),
         dict(type="open",url=URLS[1]),
         dict(type="select",id="dom_id:dropdown",value="2"),
         dict(type="api_get",url=URLS[2],expected={"userId":1,"id":1,"title":"delectus aut autem","completed":False}),
         dict(type="finish")]

class BrokerTests(unittest.TestCase):
    def test_redirect_policy(self):
        from g3_https_origin import verify_redirect
        source,dest,third="https://example.org/start","https://example.org/end","https://example.org/third"
        cross="https://example.com/end"
        urls=[source,dest,third,cross]
        for pairs in ([(source,cross)],[(source,source)],[(dest,third),(source,dest)],
                      [(source,dest),(source,third)],[(source,dest+"/extra")]):
            with self.assertRaises(ValueError):PublicSession(urls,lambda _:True,redirects=pairs)
        with patch("g3_https_origin.resolve",return_value="93.184.216.34"),patch("g3_https_origin.PinnedHTTPS") as cls:
            response=cls.return_value.getresponse.return_value
            response.status=302
            for locations in [[],[dest,dest],[cross],["//example.org/end"],[dest+"?a=1"],["/end#data"]]:
                response.getheaders.return_value=[("location",v) for v in locations]
                with self.assertRaises((ValueError,PermissionError)):verify_redirect(source,dest)
            for value in [dest,"/end"]:
                response.getheaders.return_value=[("Location",value)]
                self.assertEqual(verify_redirect(source,dest),302)
            response.status=200
            with self.assertRaises(ValueError):verify_redirect(source,dest)
            self.assertEqual(cls.call_count,cls.return_value.close.call_count)

    def test_redirect_navigation(self):
        source,dest="https://example.org/start","https://example.org/end"
        grant=dict(redirects=[(source,dest)])
        with PublicSession([source,dest],lambda _:True,**grant) as session:
            with patch("g3_public_session.verify_redirect",return_value=302) as verify, patch.object(
                session,"_get",return_value={"security_headers":{},"media":"text/html","body":"<title>Fresh</title>"}) as get:
                result=session.execute(dict(type="navigate",url=source,expected_title="Fresh"),
                    lambda q:q["redirect_to"]==dest)
                self.assertEqual(result["redirect_status"],302)
                self.assertEqual(session.page.url,dest)
                verify.assert_called_once_with(source,dest)
                get.assert_called_once_with(dest,False)
        with PublicSession([source,dest],lambda _:True,**grant) as session:
            with patch("g3_public_session.verify_redirect") as verify:
                with self.assertRaises(PermissionError):
                    session.execute(dict(type="open",url=source),lambda _:False)
                verify.assert_not_called()

    def test_link_popup(self):
        source,dest="https://example.org/start","https://example.org/end"
        def doc(body):return dict(security_headers={},media="text/html",body=body)
        a=dict(type="public_popup",id="dom_id:more",url=dest,expected_title="Details")
        for href in ["/end","/other"]:
            link=doc('<a target="_blank" id="more" href="'+href+'">Details</a>')
            with PublicSession([source,dest],lambda _:True) as s:
                with patch.object(s,"_get",side_effect=[link,doc("<title>Details</title>")]) as get:
                    s.execute(dict(type="open",url=source),lambda _:True)
                    if href=="/end":
                        self.assertTrue(s.execute(a,lambda _:True)["verified"])
                        self.assertEqual(s.page.url,dest)
                        self.assertEqual(s.context.pages,[s.page])
                        self.assertEqual(get.call_count,2)
                    else:
                        with self.assertRaises(ValueError):s.execute(a,lambda _:True)
                        self.assertEqual(get.call_count,1)

    @unittest.skipUnless(os.getenv("OPENDIVE_PUBLIC_BINARY"),"set path to trusted executable")
    def test_redirect_broker(self):
        origin="https://httpbin.org"
        source,dest=origin+"/relative-redirect/1",origin+"/get"
        cmd=[os.environ["OPENDIVE_PUBLIC_BINARY"],"browser","--execute","--trusted-public-https",
             "--session","--origin",origin,"--python",sys.executable,"--allow-url",source,
             "--allow-redirect",source,dest]
        denied=subprocess.run(cmd,input="",text=True,capture_output=True,timeout=8)
        self.assertNotEqual(denied.returncode,0)
        self.assertIn("redirect endpoints",denied.stderr)
        if os.getenv("OPENDIVE_PUBLIC_SMOKE")!="1":return
        data="y\\n"+json.dumps(dict(type="open",url=source))+'\\ny\\n{"type":"finish"}\\ny\\n'
        live=subprocess.run(cmd+["--allow-url",dest],input=data,text=True,capture_output=True,timeout=35)
        print(live.stdout,live.stderr)
        self.assertEqual(live.returncode,0,live.stderr)
        observations=[e["observation"] for e in map(json.loads,live.stdout.splitlines()) if e.get("ok")]
        self.assertEqual(observations[0]["redirect_status"],302)
        self.assertEqual(observations[0]["current_url"],dest)

    def test_api_write(self):
        url="https://example.com/"
        a=dict(type="public_post",url=url,form=True,fields={"name":"A"},verify_url=url,before={"id":1},expected={"id":2})
        def state(i):return {"media":"application/json","body":json.dumps({"id":i})}
        for before,after,allow,calls,ok in [(1,2,False,0,False),(2,2,True,0,False),(1,1,True,1,False),(1,2,True,1,True)]:
            s=PublicSession([url],lambda _:True,posts=[url])
            with patch.object(s,"_get",side_effect=[state(before),state(after)]), patch("g3_public_session.post_fields",return_value=204) as send:
                if ok:self.assertTrue(s.execute(a,lambda _:allow)["verified"])
                else:
                    with self.assertRaises((PermissionError,ValueError,RuntimeError)):s.execute(a,lambda _:allow)
                    with self.assertRaises(RuntimeError):s.execute(a,lambda _:True)
                self.assertEqual(send.call_count,calls)

    @unittest.skipUnless(os.getenv("OPENDIVE_PUBLIC_BINARY"),"set path to trusted executable")
    def test_broker(self):
        binary=Path(os.environ["OPENDIVE_PUBLIC_BINARY"]).resolve(strict=True)
        cmd=[str(binary),"browser","--execute","--trusted-public-https","--session",
             "--origin","https://www.selenium.dev","--python",sys.executable]
        for url in URLS:cmd.extend(["--allow-url",url])
        def run(frames):
            result=subprocess.run(cmd,input="\n".join(frames)+"\n",capture_output=True,text=True,encoding="utf8",timeout=75)
            events=[json.loads(l) for l in result.stdout.splitlines()]
            self.assertEqual(events[0]["public_session"]["urls"],URLS)
            print(result.stdout, result.stderr,flush=True)
            return result,events
        for frames in [["n"],["y",json.dumps(dict(type="open",url=URLS[0]+"?unapproved"))],
                       ["y",json.dumps(ACTIONS[0]),"n"]]:
            r,e=run(frames)
            self.assertNotEqual(r.returncode,0)
            self.assertFalse(any(row.get("ok") for row in e))
        if os.getenv("OPENDIVE_PUBLIC_SMOKE")!="1":return
        r,e=run(["y"]+[x for a in ACTIONS for x in (json.dumps(a),"y")])
        self.assertEqual(r.returncode,0,r.stderr)
        self.assertTrue(e[-1]["context_closed"])
        replies=[row for row in e if row.get("ok")]
        self.assertEqual(len(replies),len(ACTIONS))
        self.assertEqual(len({row["worker_pid"] for row in replies}),1)
        current="about:blank"
        for row in e[1:]:
            if row.get("approval_required"):self.assertEqual(row["source_url"],current)
            if row.get("ok"):
                current=row["observation"]["current_url"]
                self.assertIn(current,URLS)
                self.assertTrue(row["observation"]["verified"])


if __name__=="__main__":unittest.main()
