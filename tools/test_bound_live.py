"""Protocol regressions for one-observation Gemini Live review."""
import io
import json
import unittest

from benchmark_bound_grounding import sha_image, strict_live


class ObservationSocket:
    def __init__(self, events, early=None):
        self.events = events
        self.messages = []
        self.replies = [{"setupComplete": {}}]
        self.early = early
        self.closed = False

    def send(self, raw):
        packet = json.loads(raw)
        self.messages.append(packet)
        if setup := packet.get("setup"):
            self.offer = setup["tools"][0]["functionDeclarations"][0]["name"]
        if "video" in packet.get("realtimeInput", {}) and self.early:
            self.replies.append(self.early)
        if "text" in packet.get("realtimeInput", {}):
            self.replies.extend(self.events(self.offer))

    def recv(self, timeout):
        if self.replies:
            return json.dumps(self.replies.pop(0))
        raise TimeoutError

    def close(self):
        self.closed = True


def tool(name, *, status="target", candidate="c1"):
    return {"toolCall": {"functionCalls": [{"name": name, "id": "provider-call",
            "args": {"status": status, "candidate": candidate}}]}}


def terminal(*, image=True):
    detail = [{"modality": "IMAGE", "tokenCount": 23}] if image else [{"modality": "TEXT", "tokenCount": 9}]
    return {"serverContent": {"turnComplete": True, "interactionStatus": "IDLE"},
            "usageMetadata": {"promptTokensDetails": detail}}


class BoundLiveTest(unittest.TestCase):
    def observe(self, events, early=None):
        socket = ObservationSocket(events, early)
        image = b"owned development observation"
        candidates = [{"id": "c1", "region": {"x": 10, "y": 4, "width": 8, "height": 6}}]
        result = strict_live("test-credential-for-unit-test", image, "Select the control", candidates,
                             connector=lambda *args, **kwargs: socket, image_lead=.002)
        self.assertTrue(socket.closed)
        self.assertNotIn("sessionResumption", socket.messages[0]["setup"])
        self.assertEqual(result["submitted_image_digest"], sha_image(image))
        return result, socket

    def test_intermediate_utterance_does_not_end_observation(self):
        result, socket = self.observe(lambda offer: [
            {"serverContent": {"turnComplete": True, "interactionStatus": "IN_PROGRESS"}},
            tool(offer), terminal()])
        self.assertTrue(result["strictly_bound"])
        self.assertEqual(result["proposal"]["box"], [10, 4, 18, 10])
        self.assertEqual(socket.messages[-1]["toolResponse"]["functionResponses"][0]["response"], {"executed": False})

    def test_early_response_does_not_bind_to_later_query(self):
        result, socket = self.observe(lambda _: [], early=tool("old_offer"))
        self.assertEqual(result["rejection"], "pre_query_output")
        self.assertEqual(len(socket.messages), 2)

    def test_wrong_or_repeated_tool_call_cannot_bind(self):
        for events in (lambda _: [tool("old_offer"), terminal()],
                       lambda offer: [tool(offer), tool(offer), terminal()]):
            with self.subTest(events=events):
                result, _ = self.observe(events)
                self.assertFalse(result["strictly_bound"])
                self.assertEqual(result["rejection"], "unexpected_tool_call")

    def test_interruption_and_missing_image_usage_cannot_bind(self):
        result, _ = self.observe(lambda offer: [tool(offer), {"toolCallCancellation": {}}, terminal()])
        self.assertEqual(result["rejection"], "interrupted")
        result, _ = self.observe(lambda offer: [tool(offer), terminal(image=False)])
        self.assertFalse(result["strictly_bound"])

    def test_candidate_must_be_known_and_consistent_with_status(self):
        result, _ = self.observe(lambda offer: [tool(offer, status="ambiguous"), terminal()])
        self.assertEqual(result["rejection"], "invalid_proposal_or_protocol")
        result, _ = self.observe(lambda offer: [tool(offer, candidate="c9"), terminal()])
        self.assertEqual(result["rejection"], "invalid_proposal_or_protocol")
        result, _ = self.observe(lambda offer: [tool(offer, status="ambiguous", candidate="none"), terminal()])
        self.assertEqual(result["proposal"], {"status": "ambiguous", "box": None, "candidate": None})


class CandidateAnnotationTest(unittest.TestCase):
    def test_marker_label_does_not_cover_small_icon(self):
        from PIL import Image
        from benchmark_live_candidate_replay import annotate_candidates

        image = Image.new("RGB", (48, 48), "#123456")
        candidate = {"id": "c1", "region": {"x": 16, "y": 16, "width": 16, "height": 16}}
        marked, selectable = annotate_candidates(image, [candidate])
        self.assertEqual(selectable, [candidate])
        with Image.open(io.BytesIO(marked)) as annotated:
            self.assertEqual(annotated.getpixel((24, 24)), image.getpixel((24, 24)))

    def test_candidate_without_room_for_label_is_not_selectable(self):
        from PIL import Image
        from benchmark_live_candidate_replay import annotate_candidates

        candidate = {"id": "c1", "region": {"x": 1, "y": 1, "width": 18, "height": 18}}
        _, selectable = annotate_candidates(Image.new("RGB", (20, 20)), [candidate])
        self.assertEqual(selectable, [])


if __name__ == "__main__":
    unittest.main()
