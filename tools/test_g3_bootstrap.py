"""Check the actual embedded source can authenticate without Playwright."""
import json
from pathlib import Path
import subprocess
import sys
import unittest


class BrowserBootstrapTest(unittest.TestCase):
    def test_loads_no_site_packages_before_broker_go(self):
        tools = Path(__file__).resolve().parent
        process = subprocess.run(
            [sys.executable, "-I", "-S", "-B", "-c", source_loader(), str(tools)],
            input=b"OPENDIVE_BROWSER_START_V1\n", capture_output=True, timeout=10,
        )
        self.assertEqual(process.returncode, 0, process.stderr)
        response = json.loads(process.stdout)
        self.assertIs(response["ready"], True)
        self.assertGreater(response["worker_pid"], 0)


def source_loader():
    # Read the same two files without putting their source on the Windows
    # command line. This test closes stdin before GO, so Chromium stays stopped.
    return """from pathlib import Path
import sys
p=Path(sys.argv[1])
code='\\n'.join((p/n).read_text(encoding='utf-8') for n in ('g3_browser.py','g3_embedded_worker.py'))
exec(compile(code,'<browser-handshake-test>','exec'))
"""


if __name__ == "__main__":
    unittest.main()
