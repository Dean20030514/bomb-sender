"""expected_interval / paste_commit_delay。"""

import os
import random
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class ExpectedIntervalTests(unittest.TestCase):
    def test_jitter_zero(self):
        for delay in (0.0, 0.5, 3.0, 10.0):
            with self.subTest(delay=delay):
                self.assertAlmostEqual(bomb.expected_interval(delay, 0), delay, places=12)

    def test_jitter_not_larger_than_delay_is_free(self):
        # delay ± jitter 全落在 >= 0 区间时，max(间隔, 0) 的期望就是 delay
        cases = [(3.0, 0.5), (3.0, 1.0), (3.0, 3.0), (5.0, 4.99), (10.0, 2.0)]
        for delay, jitter in cases:
            with self.subTest(delay=delay, jitter=jitter):
                self.assertAlmostEqual(bomb.expected_interval(delay, jitter), delay, places=12)

    def test_negative_inputs_clamped(self):
        self.assertAlmostEqual(bomb.expected_interval(3.0, -1.0), 3.0, places=12)
        self.assertAlmostEqual(bomb.expected_interval(-5.0, 1.0), 0.25, places=12)
        self.assertAlmostEqual(bomb.expected_interval(-5.0, 0.0), 0.0, places=12)

    def test_jitter_larger_than_delay_closed_form(self):
        # delay - jitter < 0 时，E[max(X,0)] = (delay+jitter)^2 / (4*jitter)
        cases = [
            (3.0, 5.0, 3.2),
            (0.0, 10.0, 2.5),
            (2.0, 6.0, 8.0 / 3.0),
            (10.0, 20.0, 11.25),
            (1.0, 1.5, 6.25 / 6.0),
        ]
        for delay, jitter, want in cases:
            with self.subTest(delay=delay, jitter=jitter):
                got = bomb.expected_interval(delay, jitter)
                self.assertAlmostEqual(got, want, places=12)
                self.assertAlmostEqual(got, (jitter + delay) ** 2 / (4 * jitter), places=12)

    def test_monotonic_in_jitter(self):
        prev = bomb.expected_interval(3.0, 0.0)
        for step in range(1, 41):
            jitter = step * 0.25
            cur = bomb.expected_interval(3.0, jitter)
            with self.subTest(jitter=jitter):
                self.assertGreaterEqual(cur, prev - 1e-12)
            prev = cur

    def test_monte_carlo_sanity(self):
        # 固定种子，宽松容差：验证闭式解和直接抽样一致（不是精确值断言）
        rng = random.Random(20261209)
        samples = 20000
        for delay, jitter in ((3.0, 5.0), (2.0, 6.0), (0.0, 10.0), (1.0, 2.0)):
            total = 0.0
            for _ in range(samples):
                total += max(delay + rng.uniform(-jitter, jitter), 0.0)
            sampled = total / samples
            closed = bomb.expected_interval(delay, jitter)
            with self.subTest(delay=delay, jitter=jitter):
                self.assertAlmostEqual(sampled, closed, delta=0.2)


class PasteCommitDelayTests(unittest.TestCase):
    """断言按模块常量走，改节奏常数不用改测试。"""

    per_char = bomb.PASTE_COMMIT_PER_CHAR
    floor = bomb.PASTE_COMMIT_FLOOR
    ceil = bomb.PASTE_COMMIT_CEIL

    def test_floor(self):
        for text in ("", None, "a", "abcd", "a" * 3, "中文"):
            with self.subTest(text=text):
                self.assertEqual(bomb.paste_commit_delay(text), self.floor)

    def test_growth_is_linear_before_ceiling(self):
        for n in (10, 20, 25):
            with self.subTest(n=n):
                self.assertAlmostEqual(
                    bomb.paste_commit_delay("a" * n), n * self.per_char, places=12
                )

    def test_ceiling(self):
        for length in (200, 5000):
            with self.subTest(length=length):
                self.assertEqual(bomb.paste_commit_delay("a" * length), self.ceil)

    def test_monotonic_non_decreasing(self):
        values = [bomb.paste_commit_delay("a" * n) for n in range(0, 401)]
        for i in range(len(values) - 1):
            with self.subTest(n=i):
                self.assertLessEqual(values[i], values[i + 1] + 1e-12)

    def test_custom_bounds(self):
        self.assertEqual(bomb.paste_commit_delay("a", floor=0.5, ceil=5.0), 0.5)
        self.assertEqual(bomb.paste_commit_delay("a" * 1000, floor=0.01, ceil=0.02), 0.02)
        self.assertAlmostEqual(
            bomb.paste_commit_delay("a" * 100, floor=0.0, ceil=10.0),
            100 * self.per_char,
            places=12,
        )

    def test_counts_characters_not_bytes(self):
        # 中文按字计（len 而不是 UTF-8 字节数）
        self.assertEqual(bomb.paste_commit_delay("中文"), bomb.paste_commit_delay("ab"))
        self.assertAlmostEqual(
            bomb.paste_commit_delay("中" * 20), 20 * self.per_char, places=12
        )


if __name__ == "__main__":
    unittest.main()
