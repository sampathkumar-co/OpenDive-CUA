import unittest

from correlate import correlate, read_observer


class ObserverTests(unittest.TestCase):
    def setUp(self):
        self.producer = {"edge_times_ns": [100, 300], "expected_edges": 2,
                         "pulses": [{"tile": [10, 20], "producer_periods": 1}]}
        self.wgc = {"pulse_trials": [{"tile": [10, 20], "observed_edges": 2,
                                      "edge_offsets_from_start_us": [0, 100]}]}

    def test_rdc_failure_preserves_wgc_evidence_without_a_pixel_claim(self):
        header, samples, observer = read_observer(
            ["DXGI timing probe: DuplicateOutput HRESULT=2289696772"]
        )
        report = correlate(self.wgc, self.producer, header, samples, observer)
        self.assertEqual(report["independent_observer"]["code"], "DXGI_ERROR_UNSUPPORTED")
        self.assertEqual(report["pulse_trials"][0]["wgc_observed_tile_edges"], 2)
        self.assertEqual(report["pulse_trials"][0]["finding"], "independent_pixel_observation_unavailable")

    def test_same_output_fallback_keeps_attempts_and_classifies_pixels(self):
        header, samples, observer = read_observer([
            '{"kind":"desktop_session","wts_client_protocol":2}',
            '{"kind":"duplication_attempt","api":"DuplicateOutput","hresult":2289696772}',
            '{"kind":"duplication_attempt","api":"DuplicateOutput1","hresult":0}',
            '{"qpc_hz":1000000000,"samples":1,"pixel_oracle_enabled":true}',
            '{"acquired_qpc":200,"last_present_qpc":150,"mask":1,'
            '"accumulated_frames":1,"rectangles_coalesced":false}',
        ])
        report = correlate(self.wgc, self.producer, header, samples, observer)
        self.assertEqual(len(report["independent_observer"]["diagnostics"]), 3)
        self.assertEqual(report["pulse_trials"][0]["finding"],
                         "desktop_output_contained_pulse_and_wgc_observed_tile_transition")

    def test_empty_approved_capture_keeps_diagnostics_without_pixel_evidence(self):
        header, samples, observer = read_observer([
            '{"kind":"duplication_attempt","api":"DuplicateOutput","hresult":0}',
            "DXGI timing probe: no output samples in approved scope",
        ])
        result = correlate(self.wgc, self.producer, header, samples, observer)
        self.assertEqual(result["independent_observer"]["state"], "unavailable")
        self.assertEqual(result["independent_observer"]["diagnostics"][0]["hresult"], 0)
        self.assertEqual(result["pulse_trials"][0]["finding"], "independent_pixel_observation_unavailable")

    def test_missing_or_failed_trace_does_not_become_success(self):
        with self.assertRaises(ValueError):
            read_observer(['{"kind":"duplication_attempt","api":"DuplicateOutput","hresult":0}'])
        with self.assertRaises(ValueError):
            read_observer(['{"qpc_hz":1000000000,"samples":2}',
                           "DXGI timing probe: AcquireNextFrame HRESULT=2289696806"])
        with self.assertRaises(ValueError):
            correlate(self.wgc, self.producer, {"qpc_hz": 1000000000, "samples": 1}, [])


if __name__ == "__main__":
    unittest.main()
