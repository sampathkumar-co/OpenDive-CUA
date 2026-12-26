"""Deterministic tests for voice safety, transport and Windows audio framing."""
import base64
import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import queue
import subprocess
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import operator_app
from operator_voice import Controls, Conversation, VoicePanel
from voice_audio import Activity, FRAME_BYTES, WasapiAecCapture, WaveFormat, WaveHeader
from voice_live import ASR, Config, GeminiLive, VoiceError, clean_text, decode_audio, read_words, spoken_answer, stop_requested, usage_fields
from voice_socket import ConnectionClosed, InvalidStatus, connect
from voice_text import ChatConfig, answer


class VoiceTests(unittest.TestCase):
    def test_transport_uses_explicit_audio_activity_and_no_tools(self):
        socket = Mock()
        socket.recv.return_value = '{"setupComplete":{}}'
        connector = Mock(return_value=socket)
        client = GeminiLive(Config("gemini-4-live"), "local-test-key-1234567890", connector=connector)
        client.connect()
        with self.assertRaises(VoiceError):
            client.audio(bytes(640))
        client.begin()
        client.audio(bytes(640))
        client.end()
        client.end()
        client.close()
        frames = [json.loads(call.args[0]) for call in socket.send.call_args_list]
        self.assertEqual(len(frames), 4)
        setup = frames[0]["setup"]
        self.assertNotIn("tools", setup)
        self.assertEqual(setup["generationConfig"]["responseModalities"], ["AUDIO"])
        self.assertTrue(setup["realtimeInputConfig"]["automaticActivityDetection"]["disabled"])
        self.assertIn("activityStart", frames[1]["realtimeInput"])
        msg = frames[2]["realtimeInput"]["audio"]
        self.assertEqual(msg["mimeType"], "audio/pcm;rate=16000")
        self.assertEqual(base64.b64decode(msg["data"]), bytes(640))
        self.assertIn("activityEnd", frames[3]["realtimeInput"])
        address, headers = connector.call_args.args
        self.assertTrue(address.startswith("wss://generativelanguage.googleapis.com/"))
        self.assertNotIn("local-test-key", address)
        self.assertEqual(headers, {"x-goog-api-key": "local-test-key-1234567890"})

    def test_transcribe_setup_does_not_request_audio(self):
        cfg = Config(ASR)
        self.assertEqual(cfg.setup(system="ignored")["setup"]["generationConfig"],
                         {"responseModalities": ["TEXT"]})
        self.assertNotIn("systemInstruction", cfg.setup()["setup"])
        self.assertNotIn("outputAudioTranscription", cfg.setup()["setup"])

    def test_resume_handle_is_used_only_explicitly(self):
        socket = Mock()
        socket.recv.side_effect = ['{"setupComplete":{}}',
                                   '{"sessionResumptionUpdate":{"resumable":true,"newHandle":"opaque"}}',
                                   '{"setupComplete":{}}', '{"setupComplete":{}}']
        client = GeminiLive(Config("gemini-4-live"), "local-test-key-1234567890",
                            connector=Mock(return_value=socket))
        client.connect()
        client.read()
        client.connect(resume=True)
        client.connect()
        configs = [json.loads(call.args[0])["setup"] for call in socket.send.call_args_list]
        self.assertEqual([config["sessionResumption"] for config in configs],
                         [{}, {"handle": "opaque"}, {}])

    def test_pcm_validation(self):
        good = {"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": "AAA="}}
        self.assertEqual(decode_audio(good), b"\0\0")
        good["inlineData"]["mimeType"] = "audio/pcm;rate=16000"
        with self.assertRaises(VoiceError):
            decode_audio(good)
        self.assertEqual(decode_audio({"text": "hello"}), b"")
        if os.name == "nt":
            self.assertEqual(ctypes.sizeof(WaveFormat), 18)
            self.assertEqual(ctypes.sizeof(WaveHeader), 48 if ctypes.sizeof(ctypes.c_void_p) == 8 else 32)

    def test_usage_and_untrusted_transcript(self):
        self.assertEqual(clean_text("abc\u202e\x00def"), "abcdef")
        self.assertTrue(stop_requested("  Stop Now!  "))
        self.assertFalse(stop_requested("Do not stop now"))
        self.assertEqual(usage_fields({"totalTokenCount": True, "promptTokenCount": 9,
                                      "invalid": "token"}), {"promptTokenCount": 9})

    def test_vad_silence_preroll_and_hangover(self):
        silence = bytes(FRAME_BYTES)
        voice = b"\xff\x0f" * (FRAME_BYTES // 2)
        vad = Activity()
        for _ in range(10):
            self.assertEqual(vad.feed(silence), (False, (), False))
        for _ in range(2):
            self.assertEqual(vad.feed(voice), (False, (), False))
        start, captured, end = vad.feed(voice)
        self.assertTrue(start)
        self.assertEqual(len(captured), 9)
        self.assertFalse(end)
        for _ in range(24):
            self.assertFalse(vad.feed(silence)[2])
        self.assertTrue(vad.feed(silence)[2])
        self.assertFalse(vad.active)

    def test_live_acts_on_finished_words_once_and_before_the_reply(self):
        events = Mock()
        worker = Conversation(Mock(active=False), Controls(), events)
        worker.controls.direct.set()
        worker.waiting = True
        worker.incoming({"serverContent": {"inputTranscription": {"text": "Put amber in Note", "finished": True}}})
        self.assertEqual([call.args[0] for call in events.call_args_list], ["spoken"])
        self.assertEqual(events.call_args.args[1][0], "Put amber in Note")
        worker.incoming({"serverContent": {"turnComplete": True}})
        self.assertEqual([call.args[0] for call in events.call_args_list].count("spoken"), 1)
        worker.waiting = True
        worker.incoming({"serverContent": {"inputTranscription": {"text": "stop", "finished": True}}})
        self.assertEqual(events.call_args.args[0], "stop")
        self.assertTrue(worker.controls.closed.is_set())

    def test_answers_are_whole_phrases_in_two_languages(self):
        for text in ("Yes.", "yes, do it", "Sare", "అవును.", "సరే", "Go ahead!", "OK cheyyi"):
            self.assertIs(spoken_answer(text), True, text)
        for text in ("No.", "Don’t", "vaddu", "వద్దు.", "cancel that", "No, don't do it"):
            self.assertIs(spoken_answer(text), False, text)
        for text in ("yes and delete the rest", "no, put blue 9 in Note", "always allow", "okay google", "", "note lo milk ani pettu"):
            self.assertIsNone(spoken_answer(text), text)
        for text in ("Stop!", "aapu", "ఆపండి.", "stop cheyyi"):
            self.assertTrue(stop_requested(text), text)

    def test_one_reader_knows_stop_no_and_yes(self):
        """Repeats and small words change nothing. A word that names something makes it an instruction."""
        for text in ("stop stop", "Just stop.", "ok stop", "OK, stop!", "stop right now", "stop everything", "no stop", "wait, stop", "please stop it", "stop typing", "can you stop",
                     "Stop what you're doing", "don't do it stop", "Put milk in Note. Stop.", "Stop, that is wrong", "aapu aapu", "sare aapu", "vaddu, aapu", "ఇక ఆపు", "స్టాప్\u200c"):
            self.assertEqual(read_words(text), "stop", text)
        for text in ("no no", "No. No.", "no please don't", "don't do it", "Don't send it", "no, don't press that", "leave it", "never mind", "cancel that", "ok no", "yes no",
                     "wait", "Hold on.", "ok wait a second", "pause", "vaddu vaddu", "adi vaddu", "వద్దు వద్దు", "అది వద్దు", "Press Send. No, no."):
            self.assertEqual(read_words(text), "no", text)
        for text in ("yes yes", "yes, go ahead", "ok do it", "సరే, చెయ్యి"):
            self.assertEqual(read_words(text), "yes", text)
        for text in ("no, put blue 9 in Note", "No, don't press Send", "stop typing in Note", "do not stop", "please don't stop", "never stop", "stop cheyyaku", "stop the timer", "press Stop",
                     "yes, and also turn Hold on", "yes but not now", "always allow this app", "don't cancel it", "don't forget that", "leave it on", "cancel the order",
                     'write "stop" in Note', 'Write "a, no, b" in Note', "Put 5 in Note, then stop", "Set Smoking to Yes, Insurance to No", "aapaku", "please", ""):
            self.assertIsNone(read_words(text), text)

    def listener(self, **client):
        events = []
        worker = Conversation(Mock(active=False, handle=None, **client), Controls(), lambda kind, value: events.append((kind, value)), automatic=True)
        worker.controls.direct.set()
        worker.utterance_started = 5
        worker.waiting = True
        return worker, events

    @staticmethod
    def said(text, finished=True, **more):
        return {"serverContent": {"inputTranscription": {"text": text, "finished": finished}, **more}}

    def test_the_end_of_speech_as_gemini_4_live_marks_it(self):
        """The real service sends the words without a mark, and then says that the person stopped speaking."""
        end, start = ({"voiceActivity": {"type": f"ACTIVITY_{which}", "audioOffset": "2.6s"}} for which in ("END", "START"))
        words = lambda text: {"serverContent": {"inputTranscription": {"text": text}}}
        for order in ([start, words("Put milk"), words(" in Note"), end], [start, end, words("Put milk in Note")]):
            worker, events = self.listener()
            for message in order:
                worker.incoming(message)
            if worker.settle:
                worker.settled()
            self.assertEqual([value[0] for kind, value in events if kind == "spoken"], ["Put milk in Note"])
            worker.incoming({"serverContent": {"generationComplete": True}})
            worker.incoming({"serverContent": {"turnComplete": True}})
            self.assertEqual([kind for kind, _ in events].count("spoken"), 1)
        # Words that come after it, or after a yes, may have a rest. They wait a moment for it.
        for order, whole in (([end, words("Delete everything"), words(" except the notes")], "Delete everything except the notes"), ([words("Yes"), end, words(" but not the second")], "Yes but not the second"), ([words("Yes"), end], "Yes")):
            worker, events = self.listener()
            for message in order:
                worker.incoming(message)
            self.assertEqual([kind for kind, _ in events], [])
            worker.incoming({"serverContent": {"outputTranscription": {"text": "Okay"}}})
            self.assertEqual([value[0] for kind, value in events if kind == "spoken"], [whole])
        # Without the end of speech they may be cut off.
        worker, events = self.listener()
        for message in (start, words("Put milk in")):
            worker.incoming(message)
        self.assertNotIn("spoken", [kind for kind, _ in events])
        worker.disconnect()
        self.assertNotIn("spoken", [kind for kind, _ in events])
        # An end that came before belongs to the words before.
        worker, events = self.listener()
        for message in (start, words("yes"), end, {"serverContent": {"turnComplete": True}}):
            worker.incoming(message)
        worker.waiting = True
        for message in (start, words("Put milk")):
            worker.incoming(message)
        self.assertEqual([value[0] for kind, value in events if kind == "spoken"], ["yes"])

    def test_words_of_another_utterance_answer_nothing(self):
        # Something finished while the person still speaks cannot be what they are saying now.
        for late, now in (("yes", " No"), ("Yes, do it.", "vaddu")):
            worker, events = self.listener()
            worker.client.active, worker.waiting = True, False
            worker.incoming(self.said(late))
            self.assertEqual(events, [])
            worker.client.active, worker.waiting = False, True
            worker.incoming(self.said(now))
            self.assertEqual([value[0] for kind, value in events if kind == "spoken"], [now.strip()])
        for late, now in (("yes", ""), ("Sare.", "yes")):
            worker, events = self.listener()
            worker.client.active = True
            worker.incoming(self.said(late))
            worker.client.active = False
            if now:
                worker.incoming(self.said(now))
            worker.incoming({"serverContent": {"turnComplete": True}})
            self.assertNotIn("spoken", [kind for kind, _ in events if kind != "draft"])
            self.assertIn(("unheard", None), events)
        # A finished stop or no is never late.
        for words, kind in (("Stop.", "stop"), ("no no", "spoken")):
            worker, events = self.listener()
            worker.client.active = True
            worker.incoming(self.said(words))
            self.assertEqual(events[0][0], kind)

    def test_a_transcript_after_its_turn_is_waited_for(self):
        for words, wanted in (("Put milk in Note", "spoken"), ("yes", "unheard"), ("no", "spoken"), ("stop", "stop")):
            worker, events = self.listener()
            worker.incoming({"serverContent": {"turnComplete": True}})
            self.assertTrue(worker.waiting, "the microphone stays closed meanwhile")
            worker.incoming(self.said(words))
            self.assertEqual([kind for kind, _ in events if kind in ("spoken", "unheard", "stop")], [wanted], words)
        worker, events = self.listener()
        worker.incoming({"serverContent": {"turnComplete": True}})
        worker.turn(True)
        self.assertTrue(worker.missing, "words that never came make the next ones start on a new connection")

    def test_only_what_was_heard_to_the_end_is_done(self):
        # The turn ends in the middle of the words.
        for words, wanted in (("Delete the old", ["unheard"]), ("yes", ["unheard"]), ("no", ["spoken"]), ("stop stop", ["stop"])):
            worker, events = self.listener()
            worker.incoming(self.said(words, False))
            worker.incoming({"serverContent": {"turnComplete": True}})
            worker.turn(True)
            self.assertEqual([kind for kind, _ in events if kind in ("spoken", "unheard", "stop")], wanted, words)
        # Fifteen seconds were over.
        for words, wanted in (("Press Send but only if", ["unheard"]), ("vaddu", ["spoken"]), ("ok stop", ["stop"])):
            worker, events = self.listener()
            worker.cut = True
            worker.incoming(self.said(words))
            self.assertEqual([kind for kind, _ in events], wanted, words)
        activity = Activity()
        voice = b"\xff\x0f" * (FRAME_BYTES // 2)
        ends = [activity.feed(voice)[2] for _ in range(760)]
        self.assertTrue(any(ends) and activity.cut)

    def test_a_later_part_of_one_turn_still_counts(self):
        for first, second, wanted in (("Put amber in Note.", " Stop.", ["spoken", "stop"]), ("Press Send", " no no", ["spoken", "spoken"]), ("Press Send", " no do not press Send", ["spoken", "spoken"]),
                                      ("Put amber in Note", "Put amber in Note", ["spoken"])):
            worker, events = self.listener()
            worker.incoming(self.said(first))
            worker.incoming(self.said(second))
            self.assertEqual([kind for kind, _ in events], wanted, second)

    def test_stop_closes_the_microphone_while_connecting(self):
        """The line breaks, the new connection is slow, and Stop comes meanwhile."""
        seen, connecting, go_on = [], threading.Event(), threading.Event()

        class Device:
            queued_bytes = 0

            def __init__(self, capture):
                self.name = "mic" if capture else "speaker"
                seen.append(self.name + " open")

            def read(self):
                time.sleep(.01)
                return [b"\x00\x20" * (FRAME_BYTES // 2)]

            def close(self):
                seen.append(self.name + " closed")

            reap = clear = lambda self: None

        class Socket:
            def __init__(self):
                self.first, self.ends = True, time.monotonic() + .3

            def send(self, text):
                seen.append("sent")

            def recv(self, timeout):
                if self.first:
                    self.first = False
                    return '{"setupComplete":{}}'
                if time.monotonic() > self.ends:
                    raise ConnectionClosed
                time.sleep(timeout)
                raise TimeoutError

            def close(self):
                seen.append("goodbye")

            def abort(self):
                pass

        def connector(*_, **__):
            if "sent" in seen:
                connecting.set()
                go_on.wait(5)
            return Socket()

        controls = Controls()
        controls.direct.set()
        client = GeminiLive(Config("gemini-4-live"), "local-test-key-1234567890", connector=connector)
        talk = Conversation(client, controls, Mock(), automatic=True, devices=Device)
        worker = threading.Thread(target=talk.run, daemon=True)
        worker.start()
        self.assertTrue(connecting.wait(5))
        self.assertEqual(seen.count("mic open"), 1)
        self.assertEqual(seen.count("mic closed"), 1, "no open microphone while there is no connection")
        talk.stop()
        sent = seen.count("sent")
        go_on.set()
        worker.join(5)
        self.assertFalse(worker.is_alive())
        self.assertEqual((seen.count("sent"), seen.count("mic open")), (sent, 1), "nothing is sent and nothing is opened after Stop")

    def test_stop_closes_the_microphone_while_a_send_hangs(self):
        hangs, go_on, client = threading.Event(), threading.Event(), Mock(active=False, handle=None)
        client.audio.side_effect = lambda _: (hangs.set(), go_on.wait(5))
        client.begin.side_effect = lambda: setattr(client, "active", True)
        client.read.return_value = None
        mic = Mock(queued_bytes=0)
        mic.read.return_value = [b"\xff\x0f" * (FRAME_BYTES // 2)] * 5
        talk = Conversation(client, Controls(), Mock(), automatic=True, devices=lambda capture: mic if capture else Mock(queued_bytes=0))
        worker = threading.Thread(target=talk.run, daemon=True)
        worker.start()
        self.assertTrue(hangs.wait(5))
        talk.stop()
        mic.close.assert_called_once()
        go_on.set()
        worker.join(5)
        mic.close.assert_called_once()

    def test_stop_ends_waiting_for_the_network(self):
        import socket
        with socket.create_server(("127.0.0.1", 0)) as listener:
            accepted = []
            threading.Thread(target=lambda: accepted.append(listener.accept()[0]), daemon=True).start()
            # A server that answers nothing: the request is sent and its answer is awaited.
            stopped = threading.Event()
            address = f"ws://127.0.0.1:{listener.getsockname()[1]}/x"
            stopped.set()
            with self.assertRaises(ConnectionClosed):
                connect(address, {}, stopped=stopped.is_set)
            for _ in range(100):
                if accepted:
                    break
                time.sleep(.01)
            with accepted[0] as other:
                other.settimeout(2)
                self.assertEqual(other.recv(100), b"", "nothing is asked for after Stop")
        ours, theirs = socket.socketpair()
        with ours, theirs:
            from voice_socket import Connection
            made = Connection(ours, 1000)
            ended = []

            def wait():
                try:
                    made.recv(10)
                except ConnectionClosed:
                    ended.append(time.monotonic())
            waiting = threading.Thread(target=wait, daemon=True)
            waiting.start()
            time.sleep(.1)
            pressed = time.monotonic()
            made.abort()
            waiting.join(5)
            self.assertLess(ended[0] - pressed, 1)
            made.close()
            theirs.settimeout(2)
            self.assertEqual(theirs.recv(100), b"", "not even a goodbye is sent")

    def test_an_event_that_fails_does_not_end_the_watch_for_a_spoken_stop(self):
        from operator_voice import VoicePanel
        panel = object.__new__(VoicePanel)
        panel.app = Mock()
        with patch.object(VoicePanel, "look", side_effect=KeyError("x")):
            panel.poll()
        panel.app.broken.assert_called_once()
        panel.app.root.after.assert_called_once_with(30, panel.poll)

    def test_talk_does_not_switch_live_on(self):
        from operator_voice import VoicePanel
        panel = object.__new__(VoicePanel)
        panel.app, panel.start, panel.controls = Mock(), Mock(), None
        panel.app.live.get.return_value = False
        panel.toggle()
        panel.app.live.set.assert_not_called()
        panel.start.assert_not_called()
        panel.app.live.get.return_value = True
        panel.toggle()
        panel.start.assert_called_once_with(listen=True)

    def test_a_broken_connection_repeats_nothing(self):
        """A dropped sentence is asked for again. One that was already carried out is not."""
        for heard in (False, True):
            events, client = Mock(), Mock(active=False, handle="x")
            worker = Conversation(client, Controls(), events, automatic=True)
            worker.controls.direct.set()
            worker.waiting = True
            if heard:
                worker.incoming({"serverContent": {"inputTranscription": {"text": "Press Send", "finished": True}}})
            worker.lost()
            client.connect.assert_called_once_with(resume=False)
            client.audio.assert_not_called()
            # The new connection reports the old sentence once more.
            worker.incoming({"serverContent": {"inputTranscription": {"text": "Press Send", "finished": True}, "turnComplete": True}})
            kinds = [call.args[0] for call in events.call_args_list]
            self.assertEqual(kinds.count("spoken"), int(heard))
            self.assertEqual(kinds.count("lost"), int(not heard))
        worker.resume_attempts = 3
        with self.assertRaises(VoiceError):
            worker.lost()

    def test_a_server_that_leaves_waits_for_the_turn(self):
        events, client = Mock(), Mock(active=False, handle="x")
        worker = Conversation(client, Controls(), events, automatic=True)
        worker.controls.direct.set()
        worker.waiting = True
        worker.incoming({"goAway": {"timeLeft": "10s"}})
        client.connect.assert_not_called()
        worker.incoming({"serverContent": {"inputTranscription": {"text": "Put milk in Note", "finished": True}}})
        self.assertEqual(events.call_args.args[1][0], "Put milk in Note")
        self.assertTrue(worker.leaving)

    def test_silence_ends_the_connection(self):
        events, client, devices = Mock(), Mock(active=False, handle=None), Mock()
        client.read.return_value = None
        client.config.transcribe = False
        devices.return_value.read.return_value = []
        devices.return_value.queued_bytes = 0
        worker = Conversation(client, Controls(), events, automatic=True, devices=devices, limit=20, quiet=.2)
        worker.controls.direct.set()
        worker.run()
        self.assertIn("quiet", [call.args[0] for call in events.call_args_list])
        self.assertTrue(worker.controls.closed.is_set())
        client.audio.assert_not_called()

    def test_silence_counts_anew_after_a_mute_and_the_end_comes_while_muted(self):
        for limit, unmute, quiet in ((20, .5, True), (.4, None, False)):
            events, client, devices = Mock(), Mock(active=False, handle=None), Mock()
            client.read.side_effect = lambda _: time.sleep(.01)
            client.config.transcribe = True
            devices.return_value.read.return_value = []
            worker = Conversation(client, Controls(), events, automatic=True, devices=devices, limit=limit, quiet=.3)
            worker.controls.muted.set()
            if unmute:
                threading.Timer(unmute, worker.controls.muted.clear).start()
            started = time.monotonic()
            worker.run()
            took = time.monotonic() - started
            self.assertEqual("quiet" in [call.args[0] for call in events.call_args_list], quiet)
            self.assertTrue(.75 < took < 5 if unmute else took < 3, took)

    def test_a_microphone_that_does_not_close_ends_the_session_all_the_same(self):
        class Stuck:
            def read(self):
                raise VoiceError("The microphone stopped")
            def close(self):
                raise subprocess.TimeoutExpired("mic", 2)
        events, client = Mock(), Mock(active=False, handle=None)
        client.config.transcribe = True
        client.read.return_value = None
        worker = Conversation(client, Controls(), events, automatic=True, devices=lambda capture: Stuck())
        worker.run()
        client.close.assert_called()
        self.assertEqual(events.call_args.args[0], "done")
        worker = Conversation(client, Controls(), events, automatic=True)
        worker.mic = Stuck()
        worker.stop()
        self.assertTrue(worker.controls.closed.is_set())
        capture = WasapiAecCapture.__new__(WasapiAecCapture)
        capture.proc, capture.readers = Mock(), []
        capture.proc.poll.return_value = None
        capture.proc.wait.side_effect = subprocess.TimeoutExpired("mic", 2)
        capture.close()
        capture.proc.kill.assert_called_once()

    def test_the_latest_whole_proposal_counts(self):
        def after(*messages):
            publish = Mock()
            worker = Conversation(Mock(active=False, config=Config("gemini-4-live", task_drafts=True)), Controls(), publish)
            worker.waiting = True
            for message in messages:
                worker.incoming(message)
            worker.incoming({"serverContent": {"turnComplete": True, "interactionStatus": "IDLE"}})
            return [call.args[1] for call in publish.call_args_list if call.args[0] == "proposal"]
        call = lambda name, text: {"toolCall": {"functionCalls": [{"name": "draft_task", "id": name, "args": {"intent": text}}]}}
        long = "Send the list to Ravi " * 30 + "but not the prices"
        self.assertEqual(after(call("a", "List reports"), call("b", "List invoices")), ["List invoices"])
        for bad in (long, "stop", ""):
            self.assertEqual(after(call("a", "List reports"), call("b", bad)), [])
        self.assertEqual(after(call("a", "List reports"), {"toolCallCancellation": {"ids": ["a"]}}), [""])
        self.assertEqual(after(call("a", "List reports"), {"toolCallCancellation": {"ids": ["z"]}}), ["List reports"])

    def panel(self):
        panel = VoicePanel.__new__(VoicePanel)
        panel.events, panel.stop_pending, panel.worker_done = queue.Queue(maxsize=96), threading.Event(), threading.Event()
        panel.chat_cancel, panel.generation, panel.local_speech, panel.controls = threading.Event(), 0, None, Controls()
        for name in ("mute_button", "transcript", "response", "usage", "draft", "proposal_button", "screen_status", "app", "state"):
            setattr(panel, name, Mock())
        panel.clear_screen_grant = Mock()
        panel.draft_clock, panel.announcement = None, ""
        return panel

    def test_nothing_heard_before_a_mute_is_used_after_it(self):
        panel = self.panel()
        for event in (("spoken", ("Delete the file", 1.0)), ("draft", "Delete the file"), ("proposal", "Delete"), ("state", "Ready")):
            panel.publish(*event)
        panel.mute()
        panel.mute()
        panel.look()
        panel.app.heard.assert_not_called()
        panel.transcript.set.assert_called_with("")
        self.assertEqual(panel.proposal, "")
        panel.state.set.assert_called_with("Ready")

    def test_only_the_latest_question_is_answered(self):
        panel, asked, go = self.panel(), [], threading.Event()
        panel.chat_cfg, panel.local_reply = object(), Mock()
        def reply(config, words, cancel):
            asked.append(words)
            if words == "first":
                go.wait(5)
            return "answer to " + words, {}
        with patch("operator_voice.answer", reply):
            panel.request_reply("first")
            first = panel.chat_thread
            panel.request_reply("second")
            go.set()
            first.join(5)
            panel.chat_thread.join(5)
        self.assertEqual(asked, ["first", "second"])
        panel.look()
        panel.local_reply.assert_called_once_with("answer to second")
        with patch("operator_voice.answer", reply):
            panel.request_reply("third")
            panel.chat_thread.join(5)
        panel.interrupt()
        panel.look()
        panel.local_reply.assert_called_once()

    def test_a_draft_that_cannot_be_used_says_why(self):
        panel = self.panel()
        for words in ("stop", "a" * 5000):
            panel.usage.set.reset_mock()
            panel.transcript.get.return_value = words
            panel.use_draft()
            panel.usage.set.assert_called_once()
        panel.app.set_voice_draft.assert_not_called()

    def test_settings_are_checked_with_clear_words(self):
        app = lambda vision: SimpleNamespace(profile=lambda: {"OPENDIVE_VISION_CONFIG": vision})
        good = '{"primary": {"provider": "gemini", "model": "m"}}'
        self.assertIn("OPENDIVE_VISION_CONFIG", operator_app.Workbench.checked_profile(app(good)))
        for bad, words in (("{", "not valid JSON"), ('{"primary":{}}', "needs a provider"), ('{"primary":{"provider":"gemini","model":" "}}', "needs a provider")):
            with self.assertRaisesRegex(ValueError, words):
                operator_app.Workbench.checked_profile(app(bad))
        # A space in the settings must not hide a key that was saved. An older place is still read.
        target = lambda text, key="OPENDIVE_GEMINI_API_KEY": operator_app.Vault.target(key, {"OPENDIVE_VISION_CONFIG": text})
        other = '{"primary":{"model":"m","provider":"gemini"}}'
        self.assertEqual(target(good), target(other))
        self.assertNotEqual(target(good), target(good.replace('"m"', '"n"')))
        self.assertNotEqual(operator_app.older_target("OPENDIVE_GEMINI_API_KEY", {"OPENDIVE_VISION_CONFIG": good}), target(good))
        self.assertEqual(target(good, "OPENDIVE_PLANNING_API_KEY"), target("", "OPENDIVE_PLANNING_API_KEY"))

    def test_the_text_beside_approve_stays_while_a_question_is_open(self):
        for pending, shown in (({"id": 1}, False), (None, True)):
            app = SimpleNamespace(skills=Mock(), recipes={"k": {}}, pending=pending, show=Mock(), tabs=Mock(), status=Mock())
            app.skills.selection.return_value = ["k"]
            operator_app.Workbench.inspect_skill(app)
            self.assertEqual(app.show.called, shown)

    def test_the_connection_itself(self):
        import hashlib
        import socket
        import struct
        big = b"b" * 70000
        frame = lambda kind, body, last=True: bytes([(0x80 if last else 0) | kind]) + (bytes([len(body)]) if len(body) < 126 else b"\x7e" + struct.pack(">H", len(body))
                                                                                       if len(body) < 65536 else b"\x7f" + struct.pack(">Q", len(body))) + body
        got = []

        def serve(listener, status, sends):
            stream, _ = listener.accept()
            with stream:
                head = b""
                while b"\r\n\r\n" not in head:
                    head += stream.recv(4096)
                key = next(line.split(": ")[1] for line in head.decode().split("\r\n") if line.startswith("Sec-WebSocket-Key"))
                proof = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
                stream.sendall(f"HTTP/1.1 {status} x\r\nSec-WebSocket-Accept: {proof if status == 101 else ''}\r\n\r\n".encode())
                for part in sends:
                    stream.sendall(part)
                stream.settimeout(2)
                try:
                    while more := stream.recv(65536):
                        got.append(more)
                except OSError:
                    pass

        def opened(status, sends, **more):
            listener = socket.create_server(("127.0.0.1", 0))
            self.addCleanup(listener.close)
            threading.Thread(target=serve, args=(listener, status, sends), daemon=True).start()
            return connect(f"ws://127.0.0.1:{listener.getsockname()[1]}/x", {"k": "v"}, **more)

        made = opened(101, [frame(1, b"one"), frame(1, b"tw", False), frame(9, b"ping"), frame(0, b"o"), frame(2, big), frame(8, b"")])
        self.assertEqual([made.recv(2), made.recv(2), made.recv(2)], [b"one", b"two", big])
        with self.assertRaises(ConnectionClosed):
            made.recv(2)
        with self.assertRaises(ConnectionClosed):
            made.send("x")
        with self.assertRaises(InvalidStatus) as refused:
            opened(403, [])
        self.assertEqual(refused.exception.status, 403)
        half = frame(1, b"slow")
        made = opened(101, [half[:3]])
        with self.assertRaises(TimeoutError):
            made.recv(.1)
        made.send("hello")
        with self.assertRaises(ConnectionClosed):
            opened(101, [frame(1, big)], max_size=1000).recv(2)
        with self.assertRaises(ValueError):
            connect("ws://example.com/", {})
        with self.assertRaises(ValueError):
            connect("wss://example.com/", {"k": "a\r\nb: c"})

    def test_words_only_draft_when_live_is_off(self):
        events = Mock()
        worker = Conversation(Mock(active=False), Controls(), events)
        worker.waiting = True
        worker.incoming({"serverContent": {"inputTranscription": {"text": "Put amber in Note", "finished": True}, "turnComplete": True}})
        self.assertNotIn("spoken", [call.args[0] for call in events.call_args_list])

    def test_model_output_has_no_action_authority(self):
        events = Mock()
        worker = Conversation(Mock(active=False), Controls(), events)
        worker.waiting = True
        worker.incoming({"toolCall": {"functionCalls": [{"name": "execute"}]},
                         "serverContent": {"outputTranscription": {"text": "Stop now."},
                                           "turnComplete": True}})
        events.assert_called_once_with("reply", "Stop now.")
        self.assertFalse(worker.controls.closed.is_set())

    def test_only_final_input_transcript_can_stop(self):
        events = Mock()
        worker = Conversation(Mock(active=False), Controls(), events)
        worker.waiting = True
        worker.incoming({"serverContent": {"inputTranscription": {"text": "Stop"}}})
        self.assertFalse(worker.controls.closed.is_set())
        worker.incoming({"serverContent": {"inputTranscription": {"text": " now.", "finished": True}}})
        self.assertTrue(worker.controls.closed.is_set())
        events.assert_called_once_with("stop", None)

    def test_mute_drops_capture_and_speaker_mode_gates_echo(self):
        devices = Mock()
        worker = Conversation(Mock(active=False), Controls(), Mock(), automatic=True, devices=devices)
        worker.capture(1, playing=True)
        worker.controls.muted.set()
        worker.capture(2, playing=False)
        devices.assert_not_called()
        worker.client.audio.assert_not_called()

    def test_transcription_reasoning_sends_no_tools_and_blocks_redirect(self):
        calls = []

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                calls.append((self.path, self.headers.get("Authorization"), data))
                if self.path.startswith("/redirect/"):
                    self.send_response(307)
                    self.send_header("Location", "/v1/chat/completions")
                    self.end_headers()
                else:
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(b'{"choices":[{"message":{"content":"Teal.", "tool_calls":[{}]}}],'
                                     b'"usage":{"total_tokens":20}}')

            def log_message(self, format, *args):
                pass

        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                base = f"http://127.0.0.1:{server.server_port}"
                stop = threading.Event()
                reply, usage = answer(ChatConfig(base + "/v1/chat/completions", "test-model"),
                                      "What is teal?", stop)
                self.assertEqual((reply, usage), ("Teal.", {"total_tokens": 20}))
                self.assertEqual(calls[0][2]["messages"][-1]["content"], "What is teal?")
                self.assertNotIn("tools", calls[0][2])
                with self.assertRaisesRegex(VoiceError, "HTTP 307"):
                    answer(ChatConfig(base + "/redirect/chat/completions", "test-model", "fixture"),
                           "Do not redirect", stop)
                self.assertEqual(len(calls), 2)
                stop.set()
                self.assertEqual(answer(ChatConfig(base + "/v1/chat/completions", "test-model"),
                                        "Do not send", stop), ("", {}))
                self.assertEqual(len(calls), 2)
            finally:
                server.shutdown()
                worker.join()

    def test_asr_final_text_becomes_draft_and_interim_does_not(self):
        events = Mock()
        transport = Mock(active=False, config=Config(ASR))
        worker = Conversation(transport, Controls(), events)
        worker.waiting = True
        worker.incoming({"serverContent": {"interimInputTranscription": {"text": "Stop now."}}})
        worker.incoming({"serverContent": {"inputTranscription": {"text": "Open reports."}}})
        events.assert_not_called()
        worker.incoming({"serverContent": {"generationComplete": True}})
        events.assert_called_once_with("draft", "Open reports.")

    def test_visual_frame_requires_live_authorization_and_fresh_session(self):
        transport=Mock(active=False, config=Config("gemini-4-live"))
        controls=Controls()
        worker=Conversation(transport,controls,Mock())
        controls.generation=2
        controls.frames.put_nowait((2, 25, "digest", "image", 0, None))
        worker.share_pending_frame(10)
        transport.image.assert_not_called()
        controls.sharing.set()
        controls.frames.put_nowait((1, 25, "digest", "image", 0, None))
        worker.share_pending_frame(10)
        transport.image.assert_not_called()
        controls.frames.put_nowait((2, 10, "digest", "image", 0, None))
        worker.share_pending_frame(10)
        transport.image.assert_not_called()
        controls.frames.put_nowait((2, 25, "digest", "image", 0, None))
        worker.share_pending_frame(10)
        transport.image.assert_called_once_with("image")
        controls.frames.put_nowait((2, 25, "second", "next", 0, None))
        worker.share_pending_frame(10.2)
        transport.image.assert_called_once()
        controls.sharing.clear()
        worker.share_pending_frame(12)
        transport.image.assert_called_once()

    def test_reenabled_sharing_does_not_send_previous_queue_epoch(self):
        transport=Mock(active=False, config=Config("gemini-4-live"))
        controls=Controls()
        controls.sharing.set()
        controls.screen_epoch=1
        controls.frames.put_nowait((0, 25, "digest", "image", 0, None))
        Conversation(transport,controls,Mock()).share_pending_frame(10)
        transport.image.assert_not_called()

    def test_repeated_screen_grant_pins_scope_crop_and_content(self):
        import hashlib
        from operator_voice import ScreenGrant

        window={"name":"Example","class":"App","pid":42}
        capture={"window":dict(window,handle=10),"process_created":91}
        crop={"x":0,"y":0,"width":2,"height":3}
        grant=ScreenGrant((1,42,"App","Example"),"gemini-4-live",capture,crop,20)
        watch={"type":"desktop_visual_watch","request":dict(capture,duration_ms=3000,state_events=True)}
        review={"prompt":"Approve exact scoped visual operation? "+json.dumps(watch)}
        self.assertTrue(grant.authorizes(review,window,10))
        self.assertFalse(grant.authorizes(review,window,20))
        watch["request"]["process_created"]=100
        self.assertFalse(grant.authorizes({"prompt":"Approve exact scoped visual operation? "+json.dumps(watch)},window,10))
        encoded=base64.b64encode(bytes.fromhex("89504e470d0a1a0a")).decode()
        digest=hashlib.sha256(encoded.encode()).hexdigest()
        details={"destination":"Google Gemini Live","model":"gemini-4-live",**capture,
                 "crop":crop,"image_sha256_base64":digest,"transfer":"once","authority":"review_only"}
        event={"prompt":"Share this exact captured window image with the active Gemini Live session? "+json.dumps(details),
            "image_review":{"sha256_base64":digest,"image":{"png_base64":encoded,"width":2,"height":3}}}
        self.assertTrue(grant.authorizes(event,window,10))
        event["image_review"]["image"]["width"]=4
        self.assertFalse(grant.authorizes(event,window,10))
        grant.remaining=0
        self.assertFalse(grant.authorizes(review,window,10))

    def test_screen_delivery_requires_the_approved_frame_digest(self):
        import hashlib
        import time
        from operator_voice import FrameTicket, VoicePanel

        panel=object.__new__(VoicePanel)
        window={"name":"Example","class":"App","pid":42}
        controls=Controls(generation=1)
        controls.sharing.set()
        panel.controls=controls
        panel.app=Mock(route_offer={"desktop":{"window":window}})
        panel.app.upload.get.return_value=True
        panel.session_model="gemini-4-live"
        panel.screen_key=panel.screen_digest=None
        panel.screen_status=Mock()
        ticket=FrameTicket(controls,(1,42,"App","Example"),window,0,None)
        encoded=base64.b64encode(bytes.fromhex("89504e470d0a1a0a")).decode()
        digest=hashlib.sha256(encoded.encode()).hexdigest()
        frame={"authority":"review_only","input_dispatched":False,"model":panel.session_model,
               "digest":digest,"image":{"png_base64":encoded},"capture":{"window":window},"crop":{}}
        panel.accept_frame(ticket,frame,time.monotonic()+10)
        self.assertTrue(controls.frames.empty())
        self.assertTrue(panel.record_screen_reply(ticket,{"image_review":{"sha256_base64":digest}}))
        panel.accept_frame(ticket,frame,time.monotonic()+10)
        self.assertFalse(controls.frames.empty())
        controls.frames.get_nowait()
        controls.screen_epoch+=1
        panel.accept_frame(ticket,frame,time.monotonic()+10)
        self.assertTrue(controls.frames.empty())

    def test_tool_only_offers_review_after_turn_completes(self):
        transport=Mock(active=False,config=Config("gemini-4-live",task_drafts=True))
        publish=Mock()
        worker=Conversation(transport,Controls(),publish)
        worker.waiting=True
        worker.incoming({"toolCall":{"functionCalls":[{"name":"draft_task","id":"one",
                       "args":{"intent":"List reports"}}]}})
        publish.assert_not_called()
        self.assertEqual(transport.send.call_args.args[0]["toolResponse"]["functionResponses"][0]["response"],
                         {"review_required":True,"executed":False})
        worker.incoming({"serverContent":{"turnComplete":True,"interactionStatus":"IN_PROGRESS"}})
        self.assertTrue(worker.waiting)
        worker.incoming({"serverContent":{"turnComplete":True,"interactionStatus":"IDLE"}})
        publish.assert_called_once_with("proposal","List reports")

    def test_reasoning_compression_and_screen_wire_fields(self):
        cfg=Config("gemini-4-live",thinking="LOW",compress_context=True,task_drafts=True)
        setup=cfg.setup()["setup"]
        self.assertEqual(setup["generationConfig"]["thinkingConfig"]["thinkingLevel"],"LOW")
        self.assertEqual(setup["contextWindowCompression"],{"slidingWindow":{}})
        self.assertEqual(setup["tools"][0]["functionDeclarations"][0]["name"],"draft_task")
        with self.assertRaises(ValueError):
            Config(ASR, task_drafts=True)
        client=GeminiLive(cfg,"local-test-key-1234567890")
        client.socket=Mock()
        client.image("aaaa")
        self.assertEqual(json.loads(client.socket.send.call_args.args[0]),
                         {"realtimeInput":{"video":{"mimeType":"image/png","data":"aaaa"}}})


if __name__ == "__main__":
    unittest.main()
