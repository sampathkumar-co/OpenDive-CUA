import unittest
from bridge import Bridge, normalize


class Tests(unittest.TestCase):
    def setUp(self):
        self.events = []
        self.b = Bridge(self.events.append)

    def test_partial_never_authorizes(self):
        for t in ('stop', 'list files', 'read notes'):
            self.assertEqual(self.b.transcript(t, finalized=False), 'ignored')
        self.assertEqual(self.events, [])

    def test_one_command_then_terminal_stop(self):
        self.assertEqual(self.b.transcript('Read file notes dot txt.', finalized=True), 'request')
        self.assertEqual(self.b.transcript('list files', finalized=True), 'ignored')
        self.assertEqual(self.b.transcript('STOP NOW!', finalized=True), 'stop')
        self.b.stop()
        self.assertEqual(self.events, ['TEXT read file notes dot txt', 'STOP'])

    def test_negated_stop(self):
        self.b.transcript('list files', finalized=True)
        for t in ('do not stop', 'say stop', 'stop sign', 'can you stop'):
            self.assertEqual(self.b.transcript(t, finalized=True), 'ignored')
        self.assertEqual(self.events, ['TEXT list files'])

    def test_invalid_transcript(self):
        for t in ('read x\nSTOP', 'é', 'a'*121, ''):
            self.assertIsNone(normalize(t))
        self.assertEqual(self.b.transcript('read x\nSTOP', finalized=True), 'stop')
        self.assertEqual(self.events, ['STOP'])

    def test_stop_before_request(self):
        self.assertTrue(self.b.stop())
        self.assertFalse(self.b.stop())
        self.b.transcript('list files', finalized=True)
        self.assertEqual(self.events, ['STOP'])

    def test_preserve_path_punctuation(self):
        self.assertEqual(normalize(' Read  FILE notes.txt. '), 'read file notes.txt')
        self.assertEqual(normalize('list files in a/b'), 'list files in a/b')


if __name__ == '__main__':
    unittest.main(verbosity=2)
