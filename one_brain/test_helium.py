"""Scripted contract checks. No real model calls."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch,Mock
import helium
import desktop
import time
from comtypes import COMError

class Check(unittest.TestCase):
    def test_fixed_proof_depends_only_on_request(self):
        self.assertEqual(helium.proof_for("Set the name to Ada"),helium.proof_for("Set the name to Ada"))
        self.assertIn("Set the name to Ada",json.dumps(helium.proof_for("Set the name to Ada")))

    def test_only_requested_evidence_and_cap(self):
        class Response:
            status=200
            def read(self):
                return json.dumps({"candidates":[{"content":{"parts":[{"text":json.dumps({"verdict":"CAN'T TELL","missing":"saved state","evidence":""})}]}}]}).encode()
        class Conn:
            def __init__(self,*args,**kwargs):pass
            def request(self,method,url,body,headers):self.body=json.loads(body)
            def getresponse(self):return Response()
            def close(self):pass
        with tempfile.TemporaryDirectory(dir=".") as tmp:
            folder=Path(tmp)
            with patch.object(helium,"HERE",folder),patch.object(helium,"LEDGER",folder/"ledger"),patch.object(helium,"saved_key",return_value="dummy"),patch.object(helium.http.client,"HTTPSConnection",Conn):
                result=helium.judge("Set name",helium.proof_for("Set name"),{"controls":[],"values":[]},"eA==")
                self.assertEqual(result["verdict"],"CAN'T TELL")
                self.assertEqual(len((folder/"ledger").read_text().splitlines()),1)
                (folder/"ledger").write_text((json.dumps({"time":time.time()})+"\n")*20)
                with self.assertRaises(helium.HeliumLimit):
                    helium.judge("Set name",helium.proof_for("Set name"),{"controls":[],"values":[]},"eA==")

    def test_com_error_clicks_unique_enabled_control_once(self):
        c=Mock()
        c.name="Add";c.role="button";c.box=(10,10,100,60);c.rid=(1,)
        c.element.CurrentIsEnabled=True
        c.state.return_value=None
        d=desktop.Desktop();d.h=d.source=1;d.frame=1;d.controls=[c]
        d.origin=(0,0);d.width=1920;d.height=1020
        with patch.object(d,"sync",return_value=1),patch("desktop.guard"),patch("desktop.inspect",return_value=[c]),patch("desktop.press",side_effect=COMError(-2147220992,"stale",None)),patch("desktop.click_point") as click:
            self.assertEqual(d.act("click_name",{"id":0}),"mouse after COM error")
            click.assert_called_once_with(1,c)

if __name__=="__main__":unittest.main()
