"""One-shot local voice protocol. No action approval or automatic resume."""
import re
import threading

STOP_WORDS = frozenset(('stop', 'stop now', 'stop opendive', 'cancel', 'cancel task'))


def normalize(text):
    if not isinstance(text, str) or not text.isascii() or any(ord(c) < 32 or ord(c) > 126 for c in text):
        return None
    text = re.sub(r' +', ' ', text.strip().lower()).rstrip('.?!').strip()
    return text if 0 < len(text) <= 120 else None


class Bridge:
    def __init__(self, emit):
        self.emit = emit
        self.delivered = False
        self.terminal = False
        self.lock = threading.RLock()

    def stop(self):
        with self.lock:
            if self.terminal:
                return False
            self.terminal = True
            self.emit('STOP')
            return True

    def transcript(self, text, *, finalized):
        with self.lock:
            if self.terminal or finalized is not True:
                return 'ignored'
            text = normalize(text)
            if text in STOP_WORDS:
                self.stop()
                return 'stop'
            if self.delivered:
                return 'ignored'
            if text is None:
                self.stop()
                return 'stop'
            # Rust broker remains the authority for allowed intents and paths.
            self.delivered = True
            self.emit('TEXT ' + text)
            return 'request'
