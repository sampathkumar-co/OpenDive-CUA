"""Windows broker subprocess tests. Injected protocol, not voice qualification."""
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from g5_fixture import Fixture, require_ci

EXE=Path(sys.argv.pop(1)).resolve()
FIXTURE="""import os,sys,time,pathlib
assert sys.argv[1:]==['--live-local-mic']
root=pathlib.Path(os.environ['G5_FIXTURE_ROOT'])
(root/'started').touch()
mode=os.environ['G5_FIXTURE_MODE']
if mode=='eof': sys.exit(0)
if mode=='invalid': print('TEXT mkdir blocked',flush=True)
elif mode=='natural': print('TEXT could you show me the contents of documents',flush=True)
elif mode=='spoken_yes': print('TEXT yes',flush=True)
else: print('TEXT read file notes dot txt',flush=True)
for i in range(200):
    if (root/'stop').exists():
        print('STOP',flush=True)
        time.sleep(10)
        break
    time.sleep(.05)
"""
class Broker(unittest.TestCase):
    def setUp(self):
        require_ci()
        self.tmp=tempfile.TemporaryDirectory(prefix='opendive-g5-',dir=os.environ['RUNNER_TEMP'])
        self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name)
        self.workspace=self.root/'workspace'
        self.workspace.mkdir()
        (self.workspace/'notes.txt').write_text('G5 fixture verified',encoding='utf8')
        self.helper=self.root/'fixture.py'
        self.helper.write_text(FIXTURE,encoding='utf8')
        self.fixture=Fixture(self.root,self.workspace,EXE)
        self.addCleanup(self.fixture.close)
    def launch(self,mode='valid',extra=()):
        if '--isolated' in extra: self.fixture.provision_read()
        env=os.environ.copy()
        env.update(G5_FIXTURE_ROOT=str(self.root),G5_FIXTURE_MODE=mode)
        p=subprocess.Popen([str(self.fixture.exe),str(self.workspace),'--voice-helper',sys.executable,
                            '--voice-script',str(self.helper),*extra],env=env,
                           stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                           text=True,encoding='utf8',errors='replace')
        self.addCleanup(self.cleanup,p)
        return p
    @staticmethod
    def cleanup(p):
        if p.poll() is None: p.kill()
        p.communicate(timeout=10)
    def test_dry_run(self):
        p=self.launch()
        out,err=p.communicate(timeout=15)
        self.assertEqual(p.returncode,0,err)
        report=json.loads(out)
        self.assertFalse(report['execute'])
        self.assertEqual(report['plan']['steps'],[{'type':'read','path':'notes.txt'}])
    def test_reject_write_and_eof(self):
        for mode in ('invalid','eof'):
            with self.subTest(mode=mode):
                p=self.launch(mode)
                out,err=p.communicate(timeout=15)
                self.assertNotEqual(p.returncode,0)
                self.assertEqual(out.strip(),'')
                self.assertFalse((self.workspace/'blocked').exists())
    def test_cloud_rejected_before_capture(self):
        p=self.launch(extra=('--cloud',))
        out,err=p.communicate(timeout=15)
        self.assertNotEqual(p.returncode,0)
        self.assertFalse((self.root/'started').exists())
    def test_opt_in_voice_cloud_fast_path_stays_local(self):
        p=self.launch(extra=('--cloud','--voice-cloud','--trusted-workspace'))
        out,err=p.communicate(timeout=15)
        self.assertEqual(p.returncode,0,err)
        self.assertEqual(json.loads(out)['source'],'offline')
        self.assertNotIn('Send only this voice transcript',err)
    def test_voice_cloud_denied_without_network_or_plan(self):
        p=self.launch('natural',extra=('--cloud','--voice-cloud','--trusted-workspace'))
        out,err=p.communicate(input='n\n',timeout=15)
        self.assertNotEqual(p.returncode,0)
        self.assertIn('Send only this voice transcript to OpenAI?',err)
        self.assertIn('voice network consent denied',err)
        self.assertEqual(out.strip(),'')
    def test_voice_cloud_requires_all_opt_ins(self):
        for flags in (('--voice-cloud',),('--voice-cloud','--cloud'),
                      ('--voice-cloud','--cloud','--isolated'),
                      ('--voice-cloud','--cloud','--trusted-workspace','--desktop')):
            with self.subTest(flags=flags):
                p=self.launch('natural',extra=flags)
                out,err=p.communicate(timeout=15)
                self.assertNotEqual(p.returncode,0,err)
                self.assertEqual(out.strip(),'')
                self.assertFalse((self.root/'started').exists())
    def test_spoken_yes_is_not_consent(self):
        p=self.launch('spoken_yes',extra=('--cloud','--voice-cloud','--trusted-workspace'))
        out,err=p.communicate(timeout=15)
        self.assertNotEqual(p.returncode,0)
        self.assertEqual(out.strip(),'')
        self.assertNotIn('Send only this voice transcript',err)
    def test_stop_while_voice_network_consent_pending(self):
        p=self.launch('natural',extra=('--cloud','--voice-cloud','--trusted-workspace'))
        lines=queue.Queue()
        def read():
            for line in p.stderr:lines.put(line)
        t=threading.Thread(target=read,daemon=True);t.start()
        deadline=time.monotonic()+12
        while True:
            remaining=deadline-time.monotonic()
            self.assertGreater(remaining,0,'network consent not reached')
            if 'Send only this voice transcript' in lines.get(timeout=remaining):break
        start=time.perf_counter()
        (self.root/'stop').touch()
        p.wait(timeout=5);t.join(timeout=2)
        self.assertNotEqual(p.returncode,0)
        self.assertEqual(p.stdout.read().strip(),'')
        print('G5_VOICE_CLOUD_CONSENT_STOP '+json.dumps(dict(ms=(time.perf_counter()-start)*1000)),flush=True)
    def test_voice_context_requires_cloud_before_capture(self):
        p=self.launch('natural',extra=('--voice-context',))
        out,err=p.communicate(timeout=15)
        self.assertNotEqual(p.returncode,0,err)
        self.assertFalse((self.root/'started').exists())
    def test_voice_context_inspection_denial(self):
        p=self.launch('natural',extra=('--cloud','--voice-cloud','--trusted-workspace','--voice-context'))
        out,err=p.communicate(input='n\n',timeout=15)
        self.assertNotEqual(p.returncode,0,err)
        self.assertIn('voice context inspection denied',err)
        self.assertNotIn('exact root names (no contents)',err)
        self.assertEqual(out.strip(),'')
    def test_voice_context_network_denial_after_actual_list(self):
        p=self.launch('natural',extra=('--cloud','--voice-cloud','--trusted-workspace','--voice-context'))
        out,err=p.communicate(input='y\nn\n',timeout=20)
        self.assertNotEqual(p.returncode,0,err)
        self.assertIn('exact root names (no contents)',err)
        self.assertIn('"notes.txt"',err)
        self.assertIn('voice network consent denied',err)
        self.assertNotIn('G5 fixture verified',err)
        self.assertEqual(out.strip(),'')
    def test_context_literal_grounding_does_not_send_network(self):
        # The lower-cased transcript must select the real spelling.
        (self.workspace/'notes.txt').rename(self.workspace/'temporary-name.txt')
        (self.workspace/'temporary-name.txt').rename(self.workspace/'Notes.txt')
        p=self.launch(extra=('--cloud','--voice-cloud','--trusted-workspace','--voice-context'))
        out,err=p.communicate(input='y\n',timeout=15)
        self.assertEqual(p.returncode,0,err)
        report=json.loads(out)
        self.assertEqual(report['source'],'voice_grounded')
        self.assertEqual(report['plan']['steps'],[{'type':'read','path':'Notes.txt'}])
        self.assertIn('Inspect selected workspace root names',err)
        self.assertNotIn('to OpenAI?',err)
    def test_context_literal_missing_path_requires_model_consent(self):
        (self.workspace/'notes.txt').unlink()
        (self.workspace/'note.txt').write_text('wrong file',encoding='utf8')
        p=self.launch(extra=('--cloud','--voice-cloud','--trusted-workspace','--voice-context'))
        out,err=p.communicate(input='y\nn\n',timeout=15)
        self.assertNotEqual(p.returncode,0,err)
        self.assertIn('voice network consent denied',err)
        self.assertEqual(out.strip(),'')
    def test_context_grounding_still_requires_action_approval(self):
        p=self.launch(extra=('--execute','--cloud','--voice-cloud','--trusted-workspace','--voice-context'))
        out,err=p.communicate(input='y\nn\n',timeout=15)
        self.assertNotEqual(p.returncode,0,err)
        self.assertIn('Approve exact action?',err)
        self.assertNotIn('G5 fixture verified',out)
        self.assertNotIn('to OpenAI?',err)
    def test_approved_read(self):
        p=self.launch(extra=('--execute','--trusted-workspace'))
        out,err=p.communicate(input='y\n',timeout=15)
        self.assertEqual(p.returncode,0,err)
        rows=[json.loads(x) for x in out.splitlines()]
        self.assertTrue(rows[0]['execute'])
        self.assertTrue(rows[-1]['ok'])
        self.assertEqual(rows[-1]['observation']['text'],'G5 fixture verified')
    def test_approved_isolated_read(self):
        # Same voice request and explicit approval, but actual AppContainer worker.
        # Retain original trusted-mode test independently, even if it fails.
        p=self.launch(extra=('--execute','--isolated'))
        out,err=p.communicate(input='y\n',timeout=30)
        self.assertEqual(p.returncode,0,err)
        rows=[json.loads(x) for x in out.splitlines()]
        self.assertTrue(rows[-1]['ok'])
        self.assertEqual(rows[-1]['observation']['text'],'G5 fixture verified')
    def test_direct_typed_read_control(self):
        # Distinguish the voice protocol from the underlying filesystem worker.
        # Run both modes even if the first fails.
        for mode in ('--trusted-workspace','--isolated'):
            with self.subTest(mode=mode):
                if mode=='--isolated': self.fixture.provision_read()
                p=subprocess.run([str(self.fixture.exe),str(self.workspace),'--intent','read notes.txt',
                    '--execute',mode],input='y\n',capture_output=True,text=True,
                    encoding='utf8',errors='replace',timeout=30)
                print('G5_TYPED_READ '+json.dumps(dict(mode=mode,exit=p.returncode,
                    stderr=p.stderr)),flush=True)
                self.assertEqual(p.returncode,0,p.stderr)
                rows=[json.loads(x) for x in p.stdout.splitlines()]
                self.assertEqual(rows[-1]['observation']['text'],'G5 fixture verified')
    def test_unprovisioned_isolation_fails_closed(self):
        p=subprocess.run([str(self.fixture.exe),str(self.workspace),'--intent','read notes.txt',
            '--execute','--isolated'],input='y\n',capture_output=True,text=True,
            encoding='utf8',errors='replace',timeout=20)
        self.assertNotEqual(p.returncode,0)
        self.assertIn('provisioned AppContainer profile',p.stderr)
        self.assertFalse(any(json.loads(line).get('ok') is True for line in p.stdout.splitlines()))
    def test_stop_while_approval_pending(self):
        p=self.launch(extra=('--execute','--trusted-workspace'))
        lines=queue.Queue()
        def read():
            for line in p.stderr: lines.put(line)
        t=threading.Thread(target=read,daemon=True)
        t.start()
        deadline=time.monotonic()+12
        while True:
            remaining=deadline-time.monotonic()
            self.assertGreater(remaining,0,'approval not reached')
            if 'Approve exact action?' in lines.get(timeout=remaining): break
        start=time.perf_counter()
        (self.root/'stop').touch()
        p.wait(timeout=5)
        elapsed=(time.perf_counter()-start)*1000
        t.join(timeout=2)
        out=p.stdout.read()
        self.assertNotEqual(p.returncode,0)
        self.assertEqual(len(out.splitlines()),1,'unexpected action result')
        self.assertEqual((self.workspace/'notes.txt').read_text(),'G5 fixture verified')
        print('G5_BROKER_STOP '+json.dumps(dict(scope='injected_fixture_stop_to_process_exit',ms=elapsed)),flush=True)
if __name__=='__main__':unittest.main(verbosity=2)
