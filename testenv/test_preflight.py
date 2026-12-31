# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
import os, tempfile, unittest
import preflight


class Preflight(unittest.TestCase):
    def runs(self, usage_before, usage_after, passes):
        d = tempfile.mkdtemp()
        run = os.path.join(d, "20261231-120000-m_x")
        os.makedirs(run)
        open(os.path.join(run, "usage.txt"), "w").write(f"before: usage {usage_before} remaining 1\nafter: usage {usage_after} remaining 1\n")
        open(os.path.join(run, "eval.log"), "w").write("passed 3/4 (75%)\n" * passes)
        return d

    def test_blocked_guardrail_and_missing_model_are_named(self):
        d = self.runs(0, 0.02, 2)
        self.assertIn("no models", preflight.problems(["m/x"], set(), 1.0, 3, d)[0])
        msgs = preflight.problems(["m/x", "other/y"], {"m/x"}, 1.0, 3, d)
        self.assertEqual(len(msgs), 1)
        self.assertIn("other/y is not allowed", msgs[0])

    def test_estimate_uses_the_dearest_past_pass_and_checks_credit(self):
        d = self.runs(0.10, 0.14, 2)  # $0.02 a pass
        self.assertAlmostEqual(preflight.past_pass_cost("m/x", d), 0.02)
        self.assertEqual(preflight.problems(["m/x"], {"m/x"}, 0.10, 3, d), [])  # needs 0.06
        low = preflight.problems(["m/x"], {"m/x"}, 0.05, 3, d)
        self.assertIn("more than", low[0])
        self.assertIsNone(preflight.past_pass_cost("new/model", d))  # falls back to $0.05 a pass


if __name__ == "__main__":
    unittest.main()
