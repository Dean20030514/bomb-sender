"""split_blocks / expand_weights / build_messages。"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class SplitBlocksTests(unittest.TestCase):
    def test_dash_separator(self):
        cases = [
            ("a\n---\nb", ["a", "b"]),
            ("a\n---\nb\n---\nc", ["a", "b", "c"]),
            ("a\n  ---  \nb", ["a", "b"]),
            ("a\n\t---\t\nb", ["a", "b"]),
            ("a\n-\n---\n--\nb", ["a\n-", "--\nb"]),
        ]
        for content, want in cases:
            with self.subTest(content=content):
                self.assertEqual(bomb.split_blocks(content, False), want)

    def test_separator_must_be_on_its_own_line(self):
        self.assertEqual(bomb.split_blocks("a---b", False), ["a---b"])
        self.assertEqual(bomb.split_blocks("a\na---b", False), ["a\na---b"])

    def test_single_block_keeps_inner_blank_lines(self):
        self.assertEqual(bomb.split_blocks("a\n\nb", False), ["a\n\nb"])

    def test_blocks_are_stripped_of_edge_newlines(self):
        self.assertEqual(bomb.split_blocks("a\n---\nb\n", False), ["a", "b"])

    def test_blank_input(self):
        self.assertEqual(bomb.split_blocks("", False), [""])
        self.assertEqual(bomb.split_blocks(None, False), [""])
        # 只有分隔符时没有内容块，回退成整段原文
        self.assertEqual(bomb.split_blocks("---", False), ["---"])

    def test_split_lines_mode(self):
        self.assertEqual(bomb.split_blocks("a\n\nb\n  c  ", True), ["a", "b", "  c  "])
        self.assertEqual(bomb.split_blocks("l1\r\nl2", True), ["l1", "l2"])

    def test_split_lines_mode_blank(self):
        self.assertEqual(bomb.split_blocks("", True), [])
        self.assertEqual(bomb.split_blocks("   ", True), [])
        self.assertEqual(bomb.split_blocks("\n\n\t\n", True), [])

    def test_split_lines_wins_over_dash_separator(self):
        self.assertEqual(bomb.split_blocks("a\n---\nb", True), ["a", "---", "b"])


class ExpandWeightsTests(unittest.TestCase):
    def test_repeat_counts(self):
        self.assertEqual(bomb.expand_weights(["a", "b"], "2,1"), ["a", "a", "b"])
        self.assertEqual(
            bomb.expand_weights(["a", "b", "c"], "3,1,1"),
            ["a", "a", "a", "b", "c"],
        )

    def test_weight_zero_drops_block(self):
        self.assertEqual(bomb.expand_weights(["a", "b"], "1,0"), ["a"])
        self.assertEqual(bomb.expand_weights(["a", "b", "c"], "2,0,1"), ["a", "a", "c"])
        self.assertEqual(bomb.expand_weights(["a", "b"], "-1,1"), ["b"])

    def test_empty_weights_keeps_blocks(self):
        for weights in ("", "   ", None):
            with self.subTest(weights=weights):
                self.assertEqual(bomb.expand_weights(["a", "b"], weights), ["a", "b"])

    def test_count_mismatch_falls_back(self):
        self.assertEqual(bomb.expand_weights(["a", "b"], "1,2,3"), ["a", "b"])
        self.assertEqual(bomb.expand_weights(["a", "b", "c"], "1,2"), ["a", "b", "c"])

    def test_bad_number_falls_back(self):
        self.assertEqual(bomb.expand_weights(["a", "b"], "x,1"), ["a", "b"])
        self.assertEqual(bomb.expand_weights(["a", "b"], "1,,1"), ["a", "b"])

    def test_float_like_weights_are_truncated(self):
        self.assertEqual(bomb.expand_weights(["a", "b"], "2.9,1"), ["a", "a", "b"])

    def test_empty_blocks(self):
        self.assertEqual(bomb.expand_weights([], ""), [])
        self.assertEqual(bomb.expand_weights([], "1"), [])

    def test_all_zero_yields_nothing(self):
        # 全 0 权重表示"一段都不要"，返回空；上层会报"没有有效内容"，
        # 不要偷偷回退成不加权版本把内容全发出去。
        self.assertEqual(bomb.expand_weights(["a", "b"], "0,0"), [])


class BuildMessagesTests(unittest.TestCase):
    def make(self, **kwargs):
        kwargs.setdefault("pools", [])
        return bomb.build_messages(kwargs.pop("cfg"), **kwargs)

    def test_count_and_numbering(self):
        cfg = bomb.Config(content="hi {n}", count=3)
        self.assertEqual(self.make(cfg=cfg), ["hi 1", "hi 2", "hi 3"])

    def test_numbering_is_one_based_and_matches_count_override(self):
        cfg = bomb.Config(content="{n}/{total}", count=10)
        msgs = self.make(cfg=cfg, count=4)
        self.assertEqual(msgs, ["1/4", "2/4", "3/4", "4/4"])

    def test_count_override_wins(self):
        cfg = bomb.Config(content="x", count=10)
        self.assertEqual(len(self.make(cfg=cfg, count=2)), 2)
        self.assertEqual(len(self.make(cfg=cfg, count=7)), 7)

    def test_count_zero_and_negative(self):
        cfg = bomb.Config(content="x", count=5)
        self.assertEqual(self.make(cfg=cfg, count=0), [])
        self.assertEqual(self.make(cfg=cfg, count=-3), [])
        self.assertEqual(self.make(cfg=bomb.Config(content="x", count=0)), [])
        self.assertEqual(self.make(cfg=bomb.Config(content="x", count=-1)), [])

    def test_empty_content(self):
        self.assertEqual(self.make(cfg=bomb.Config(content="", count=3)), [])
        self.assertEqual(self.make(cfg=bomb.Config(content="   ", count=3)), [])
        self.assertEqual(self.make(cfg=bomb.Config(content="\n\n", count=3)), [])

    def test_block_cycling(self):
        cfg = bomb.Config(content="a\n---\nb", count=5)
        self.assertEqual(self.make(cfg=cfg), ["a", "b", "a", "b", "a"])

    def test_block_cycling_with_weights(self):
        cfg = bomb.Config(content="a\n---\nb", weights="2,1", count=6)
        self.assertEqual(self.make(cfg=cfg), ["a", "a", "b", "a", "a", "b"])

    def test_split_lines_cycling(self):
        cfg = bomb.Config(content="l1\nl2\nl3", split_lines=True, count=4)
        self.assertEqual(self.make(cfg=cfg), ["l1", "l2", "l3", "l1"])

    def test_deterministic_with_seed(self):
        cfg = bomb.Config(content="{rand:a|b|c}{randint:1-9}", count=8, seed=7)
        first = self.make(cfg=cfg)
        second = self.make(cfg=cfg)
        self.assertEqual(first, second)
        self.assertEqual(len(first), 8)
        # seed 参数覆盖 cfg.seed
        self.assertEqual(self.make(cfg=cfg, seed=7), first)

    def test_chat_name_substitution(self):
        cfg = bomb.Config(content="你好 {chat}", count=2)
        self.assertEqual(self.make(cfg=cfg, chat_name="张三"), ["你好 张三", "你好 张三"])
        self.assertEqual(self.make(cfg=cfg), ["你好 {chat}", "你好 {chat}"])

    def test_chat_name_without_token_changes_nothing(self):
        cfg = bomb.Config(content="你好", count=1)
        self.assertEqual(self.make(cfg=cfg, chat_name="张三"), ["你好"])

    def test_pools_argument_is_used(self):
        cfg = bomb.Config(content="{pool}", count=3)
        self.assertEqual(self.make(cfg=cfg, pools=[["唯一"]]), ["唯一", "唯一", "唯一"])

    def test_vary_applied_to_later_items_only(self):
        cfg = bomb.Config(content="abc", count=4, vary="space", seed=5)
        msgs = self.make(cfg=cfg)
        self.assertEqual(msgs[0], "abc")
        for m in msgs[1:]:
            with self.subTest(m=m):
                self.assertTrue(m.startswith("abc"))
                self.assertGreater(len(m), 3)

    def test_total_is_count_not_cfg_count(self):
        cfg = bomb.Config(content="{n}/{total}", count=10)
        self.assertEqual(self.make(cfg=cfg, count=2)[-1], "2/2")

    def test_escaped_chat_token_stays_literal(self):
        # BUG: 文档承诺 {{ -> { 的转义，但 build_messages 渲染完又做
        # text.replace("{chat}", name)，把转义出来的字面量也换掉了。
        # 输入 Config(content="{{chat}}", count=1) + chat_name="张三"
        # 实际得到 "张三"，应为 "{chat}"（用户想发字面量 {chat}）。
        cfg = bomb.Config(content="{{chat}}", count=1)
        self.assertEqual(self.make(cfg=cfg, chat_name="张三"), ["{chat}"])

    def test_all_zero_weights_yields_no_messages(self):
        # 回归：权重全 0 时 expand_weights 返回空列表，
        # build_messages 曾经在 blocks[i % len(blocks)] 处 ZeroDivisionError。
        cfg = bomb.Config(content="a\n---\nb", weights="0,0", count=3)
        self.assertEqual(self.make(cfg=cfg), [])


if __name__ == "__main__":
    unittest.main()
