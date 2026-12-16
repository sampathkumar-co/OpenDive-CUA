"""Per-hop CPU timing, not microphone-to-action latency."""
import math
import time

class HopTiming:
    def __init__(self, hop=128, sample_rate=16000, clock=time.perf_counter_ns):
        if hop <= 0 or sample_rate <= 0:
            raise ValueError('invalid timing configuration')
        self.budget_ns = hop * 1e9 / sample_rate
        self.clock = clock
        self.durations = []
        self.backlog_ns = 0.
        self.max_backlog_ns = 0.
        self.deadlines_missed = 0
        self.started = None
    def begin(self):
        if self.started is not None:
            raise RuntimeError('hop already started')
        self.started = self.clock()
    def end(self):
        if self.started is None:
            raise RuntimeError('hop not started')
        elapsed = self.clock() - self.started
        self.started = None
        if elapsed < 0:
            raise RuntimeError('nonmonotonic clock')
        self.durations.append(elapsed)
        # Serial worker; one audio hop arrives per period. Include queue debt.
        completion = self.backlog_ns + elapsed
        self.deadlines_missed += int(completion > self.budget_ns)
        self.backlog_ns = max(0., completion - self.budget_ns)
        self.max_backlog_ns = max(self.max_backlog_ns, self.backlog_ns)
    def summary(self):
        if not self.durations or self.started is not None:
            raise RuntimeError('no completed measurement')
        ordered = sorted(self.durations)
        n = len(ordered)
        def percentile(p):
            return ordered[math.ceil(p*n)-1]/1e6
        return dict(hops=n, hop_budget_ms=self.budget_ns/1e6,
                    p50_ms=percentile(.5), p95_ms=percentile(.95),
                    p99_ms=percentile(.99), max_ms=ordered[-1]/1e6,
                    rtf=sum(ordered)/(n*self.budget_ns),
                    processing_over_budget=sum(x>self.budget_ns for x in ordered),
                    deadline_misses=self.deadlines_missed,
                    max_queue_debt_ms=self.max_backlog_ns/1e6,
                    scope='serial_cpu_compute_only_excludes_devices_and_scheduler')
