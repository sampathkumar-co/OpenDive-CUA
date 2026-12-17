import unittest
from unittest.mock import patch
from g3_public_document import observe,render_document
URL="https://example.com/"
ORIGIN="https://example.com"

class Tests(unittest.TestCase):
    def test_denial_precedes_browser(self):
        with patch("g3_public_document.render_document") as render,self.assertRaises(PermissionError):
            observe(URL,ORIGIN,lambda _:False)
        render.assert_not_called()
    def test_origin_rejected_before_fetch(self):
        with patch("g3_public_document.fetch") as fetch,self.assertRaises(ValueError):
            observe("https://other.example/",ORIGIN,lambda _:True)
        fetch.assert_not_called()
    def test_browser_offline_and_scripts_disabled(self):
        html="""<title>Independent title</title><h1>Public document</h1>
        <script>document.title='script ran';fetch('https://example.org/blocked')</script>
        <img src="https://example.org/no-network.png">
        <iframe src="https://example.org/blocked"></iframe>"""
        r=render_document(URL,html,"Independent title")
        self.assertEqual(r["headings"],["Public document"])
        self.assertEqual(r["network_mode"],"offline_document")
        self.assertFalse(r["input_dispatched"])
        self.assertFalse(r["task_outcome_verified"])
        with self.assertRaises(RuntimeError):
            render_document(URL,html,"Incorrect title")
    def test_approved_fetch_passed_to_renderer(self):
        with patch("g3_public_document.fetch",return_value={"url":URL,"media":"text/html","body":"<title>T</title>"}) as fetch:
            r=observe(URL,ORIGIN,lambda _:True,"T")
        self.assertEqual(r["title"],"T")
        self.assertEqual(fetch.call_count,1)

if __name__=="__main__":unittest.main()
