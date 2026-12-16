import unittest
from g56_enable_linear import enable_linear

# Constructor shape verified against Debian 1.3-3, source lines 1742-1749.
SOURCE = """      : EchoCanceller3Config();
      submodules_.echo_controller = std::make_unique<EchoCanceller3>(
          config, proc_sample_rate_hz(), num_reverse_channels(),
          num_proc_channels());
"""

class Patch(unittest.TestCase):
    def test_verified_constructor(self):
        result = enable_linear(SOURCE)
        addition = ("      config.filter.export_linear_aec_output =\n"
                    "          config_.echo_canceller.export_linear_aec_output;\n")
        self.assertEqual(result.count(addition),1)
        self.assertEqual(result.replace(addition,""),SOURCE)
        self.assertLess(result.index(addition),result.index("std::make_unique"))
    def test_wrong_source_refused(self):
        for text in ("",SOURCE+SOURCE,SOURCE.replace("EchoCanceller3Config();","OtherConfig();"),
                     SOURCE.replace("num_proc_channels());","other_channels());")):
            with self.assertRaises(RuntimeError):
                enable_linear(text)
    def test_second_patch_refused(self):
        with self.assertRaises(RuntimeError):
            enable_linear(enable_linear(SOURCE))

if __name__ == "__main__":
    unittest.main()
