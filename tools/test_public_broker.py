"""Development tests for signed-off public GET grants and POST uncertainty."""
import json
import os
import subprocess
import sys
import unittest
from unittest.mock import patch
from pathlib import Path
from g3_public_session import PublicSession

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
