"""Deterministic tests for voice safety, transport and Windows audio framing."""
import base64
import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import threading
import unittest
from unittest.mock import Mock

from operator_voice import Controls, Conversation
from voice_audio import Activity, FRAME_BYTES, WaveFormat, WaveHeader
from voice_live import ASR, Config, GeminiLive, VoiceError, clean_text, decode_audio, spoken_answer, stop_requested, usage_fields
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
