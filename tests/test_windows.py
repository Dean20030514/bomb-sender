"""时间窗解析与判定。"""

import os
import sys
import unittest
from datetime import datetime

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


def at(hour, minute, second=0):
    return datetime(2026, 12, 9, hour, minute, second)


class ParseWindowTests(unittest.TestCase):
    def test_normal_spans(self):
        cases = [
            ("09:00-18:00", (540, 1080)),
            ("09:00-18:00 ", (540, 1080)),
            (" 09:00 - 18:00 ", (540, 1080)),
            ("9:00-18:00", (540, 1080)),
            ("00:00-23:59", (0, 1439)),
            ("12:30-13:45", (750, 825)),
        ]
        for spec, want in cases:
            with self.subTest(spec=spec):
                self.assertEqual(bomb.parse_window(spec), want)

    def test_cross_midnight(self):
        self.assertEqual(bomb.parse_window("22:00-06:00"), (1320, 360))
        self.assertEqual(bomb.parse_window("23:59-00:00"), (1439, 0))

    def test_start_equals_end(self):
        self.assertEqual(bomb.parse_window("00:00-00:00"), (0, 0))
        self.assertEqual(bomb.parse_window("08:00-08:00"), (480, 480))

    def test_invalid(self):
        for spec in ("", None, "   ", "09:00", "09:00-", "-18:00", "09:00~18:00",
                     "09:00-18:00x", "aa:bb-cc:dd", "24:00-25:00", "09:60-18:00",
                     "09:00-18:60", "0900-1800", "09:0-18:00", "9:0-18:0"):
            with self.subTest(spec=spec):
                self.assertIsNone(bomb.parse_window(spec))


class InWindowTests(unittest.TestCase):
    def test_no_span_always_true(self):
        for hour in (0, 9, 18, 23):
            with self.subTest(hour=hour):
                self.assertIs(bomb.in_window(at(hour, 30), None), True)

    def test_start_inclusive_end_exclusive(self):
        span = bomb.parse_window("09:00-18:00")
        cases = [
            (at(8, 59), False),
            (at(9, 0), True),       # start 含
            (at(9, 1), True),
            (at(12, 0), True),
            (at(17, 59, 59), True),
            (at(18, 0), False),     # end 不含
            (at(23, 0), False),
        ]
        for now, want in cases:
            with self.subTest(now=now.strftime("%H:%M")):
                self.assertIs(bomb.in_window(now, span), want)

    def test_cross_midnight(self):
        span = bomb.parse_window("22:00-06:00")
        cases = [
            (at(21, 59), False),
            (at(22, 0), True),
            (at(23, 59), True),
            (at(0, 0), True),
            (at(3, 0), True),
            (at(5, 59), True),
            (at(6, 0), False),
            (at(12, 0), False),
        ]
        for now, want in cases:
            with self.subTest(now=now.strftime("%H:%M")):
                self.assertIs(bomb.in_window(now, span), want)

    def test_start_equals_end_means_always(self):
        for span in ((0, 0), (480, 480), (1439, 1439)):
            for hour in (0, 8, 12, 23):
                with self.subTest(span=span, hour=hour):
                    self.assertIs(bomb.in_window(at(hour, 0), span), True)

    def test_minute_granularity_ignores_seconds(self):
        span = (540, 1080)
        self.assertIs(bomb.in_window(at(9, 0, 0), span), True)
        self.assertIs(bomb.in_window(at(8, 59, 59), span), False)


if __name__ == "__main__":
    unittest.main()
