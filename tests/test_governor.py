"""RateGovernor 滚动窗口限速。"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class RateGovernorLimitTests(unittest.TestCase):
    def test_per_hour_blocks_independently(self):
        gov = bomb.RateGovernor(per_hour=2, per_day=100, per_chat_hour=100)
        self.assertIsNone(gov.check())
        gov.record()
        self.assertIsNone(gov.check())
        gov.record()
        block = gov.check()
        self.assertIsNotNone(block)
        self.assertIn("1 小时上限 2 条", block)

    def test_per_day_blocks_independently(self):
        gov = bomb.RateGovernor(per_hour=0, per_day=3, per_chat_hour=0)
        for _ in range(3):
            self.assertIsNone(gov.check())
            gov.record()
        block = gov.check()
        self.assertIsNotNone(block)
        self.assertIn("24 小时上限 3 条", block)

    def test_per_chat_hour_blocks_independently(self):
        gov = bomb.RateGovernor(per_hour=0, per_day=0, per_chat_hour=2)
        gov.record("张三")
        gov.record("张三")
        block = gov.check("张三")
        self.assertIsNotNone(block)
        self.assertIn("张三", block)
        self.assertIn("1 小时上限 2 条", block)

    def test_different_chat_key_unaffected(self):
        gov = bomb.RateGovernor(per_hour=100, per_day=100, per_chat_hour=1)
        gov.record("张三")
        self.assertIsNotNone(gov.check("张三"))
        self.assertIsNone(gov.check("李四"))
        self.assertIsNone(gov.check())        # 空 key 不查会话维度
        self.assertNotIn("", gov._chats)

    def test_global_limit_hits_every_chat(self):
        gov = bomb.RateGovernor(per_hour=2, per_day=100, per_chat_hour=100)
        gov.record("张三")
        gov.record("李四")
        self.assertIsNotNone(gov.check("王五"))

    def test_zero_means_unlimited(self):
        gov = bomb.RateGovernor(per_hour=0, per_day=0, per_chat_hour=0)
        for i in range(50):
            gov.record("张三" if i % 2 else "李四")
        self.assertIsNone(gov.check("张三"))
        self.assertIsNone(gov.check("李四"))
        self.assertIsNone(gov.check())

    def test_negative_limits_are_clamped_to_zero(self):
        gov = bomb.RateGovernor(per_hour=-5, per_day=-1, per_chat_hour=-9)
        self.assertEqual((gov.per_hour, gov.per_day, gov.per_chat_hour), (0, 0, 0))
        gov.record("张三")
        self.assertIsNone(gov.check("张三"))

    def test_day_limit_takes_precedence_over_hour(self):
        # 源码里先查 24 小时再查 1 小时，两个都到上限时报 24 小时那条
        gov = bomb.RateGovernor(per_hour=1, per_day=1, per_chat_hour=0)
        gov.record()
        block = gov.check()
        self.assertIn("24 小时上限 1 条", block)


class RateGovernorOrderingTests(unittest.TestCase):
    def test_record_then_check_ordering(self):
        gov = bomb.RateGovernor(per_hour=1, per_day=100, per_chat_hour=100)
        self.assertIsNone(gov.check())      # 还没记录 -> 放行
        gov.record()
        self.assertIsNotNone(gov.check())   # 记录后 -> 拦下

    def test_check_does_not_consume_quota(self):
        gov = bomb.RateGovernor(per_hour=2, per_day=100, per_chat_hour=100)
        gov.record()
        for _ in range(5):
            self.assertIsNone(gov.check())
        gov.record()
        self.assertIsNotNone(gov.check())

    def test_check_is_idempotent_when_blocked(self):
        gov = bomb.RateGovernor(per_hour=0, per_day=0, per_chat_hour=1)
        gov.record("张三")
        first = gov.check("张三")
        second = gov.check("张三")
        self.assertEqual(first, second)

    def test_record_without_chat_key_only_counts_globally(self):
        gov = bomb.RateGovernor(per_hour=100, per_day=100, per_chat_hour=1)
        gov.record()
        self.assertEqual(gov._chats, {})
        self.assertIsNone(gov.check("张三"))   # 全局一条，会话维度还是空的


class RateGovernorStatsTests(unittest.TestCase):
    def test_stats_does_not_raise_and_counts(self):
        gov = bomb.RateGovernor(per_hour=10, per_day=20, per_chat_hour=5)
        self.assertIsInstance(gov.stats(), str)
        gov.record("张三")
        gov.record()
        text = gov.stats()
        self.assertIn("1 小时 2 条", text)
        self.assertIn("24 小时 2 条", text)

    def test_stats_on_empty_governor(self):
        text = bomb.RateGovernor(0, 0, 0).stats()
        self.assertIn("1 小时 0 条", text)
        self.assertIn("24 小时 0 条", text)


if __name__ == "__main__":
    unittest.main()
