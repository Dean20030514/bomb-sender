"""render_template / apply_vary。"""

import os
import random
import re
import sys
import unittest
from datetime import datetime

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402

NOW = datetime(2026, 12, 9, 6, 7, 8)
ZWSP = "\u200b"


def make_ctx(index=7, total=20, pools=None, seed=1, now=NOW):
    return bomb.RenderContext(
        index=index, total=total, pools=pools if pools is not None else [],
        rng=random.Random(seed), now=now,
    )


class NumericTokenTests(unittest.TestCase):
    def test_n_plain(self):
        self.assertEqual(bomb.render_template("{n}", make_ctx(7)), "7")
        self.assertEqual(bomb.render_template("{n}", make_ctx(1)), "1")
        self.assertEqual(bomb.render_template("{n}", make_ctx(1000)), "1000")

    def test_n_formats(self):
        cases = [
            ("{n:03d}", "007"),
            ("{n:3}", "007"),      # 纯数字宽度：zfill 补 0
            ("{n:2}", "07"),
            ("{n:5}", "00007"),
            ("{n:04d}", "0007"),
            ("{n:4d}", "   7"),    # 带类型码走 format()：空格补齐
        ]
        for tpl, want in cases:
            with self.subTest(tpl=tpl):
                self.assertEqual(bomb.render_template(tpl, make_ctx(7)), want)

    def test_n_format_never_truncates(self):
        self.assertEqual(bomb.render_template("{n:2}", make_ctx(1234)), "1234")

    def test_bad_format_spec_falls_back_to_plain(self):
        self.assertEqual(bomb.render_template("{n:zz}", make_ctx(7)), "7")

    def test_aliases(self):
        for tpl in ("{index}", "{seq}", "{i}", "{N}", "{Index}"):
            with self.subTest(tpl=tpl):
                self.assertEqual(bomb.render_template(tpl, make_ctx(9)), "9")

    def test_total(self):
        ctx = make_ctx(7, 20)
        self.assertEqual(bomb.render_template("{total}", ctx), "20")
        self.assertEqual(bomb.render_template("{count}", ctx), "20")
        self.assertEqual(bomb.render_template("{total:03d}", ctx), "020")

    def test_numbering_is_independent_of_total(self):
        self.assertEqual(bomb.render_template("{n}/{total}", make_ctx(3, 3)), "3/3")


class TimeTokenTests(unittest.TestCase):
    def test_default_formats(self):
        ctx = make_ctx(now=NOW)
        self.assertEqual(bomb.render_template("{time}", ctx), "06:07:08")
        self.assertEqual(bomb.render_template("{date}", ctx), "2026-12-09")
        self.assertEqual(bomb.render_template("{datetime}", ctx), "2026-12-09 06:07:08")

    def test_custom_strftime(self):
        ctx = make_ctx(now=NOW)
        self.assertEqual(bomb.render_template("{time:%H%M}", ctx), "0607")
        self.assertEqual(bomb.render_template("{date:%Y/%m/%d}", ctx), "2026/12/09")

    def test_ts(self):
        ctx = make_ctx(now=NOW)
        self.assertEqual(bomb.render_template("{ts}", ctx), str(int(NOW.timestamp())))
        self.assertEqual(bomb.render_template("{timestamp}", ctx), str(int(NOW.timestamp())))


class UuidTokenTests(unittest.TestCase):
    def test_shape_and_uniqueness(self):
        ctx = make_ctx()
        first = bomb.render_template("{uuid}", ctx)
        second = bomb.render_template("{uuid}", ctx)
        self.assertRegex(first, re.compile(r"^[0-9a-f]{8}$"))
        self.assertNotEqual(first, second)

    def test_alias(self):
        self.assertRegex(bomb.render_template("{rand_id}", make_ctx()), r"^[0-9a-f]{8}$")


class RandomTokenTests(unittest.TestCase):
    def test_rand_domain(self):
        ctx = make_ctx(seed=7)
        seen = {bomb.render_template("{rand:a|b}", ctx) for _ in range(200)}
        self.assertEqual(seen, {"a", "b"})

    def test_rand_chinese_and_multi_char(self):
        ctx = make_ctx(seed=11)
        seen = {bomb.render_template("{rand:红|绿|蓝}", ctx) for _ in range(200)}
        self.assertEqual(seen, {"红", "绿", "蓝"})

    def test_rand_single_option(self):
        self.assertEqual(bomb.render_template("{rand:唯一}", make_ctx()), "唯一")

    def test_randint_range_and_bounds(self):
        ctx = make_ctx(seed=3)
        seen = {int(bomb.render_template("{randint:1-5}", ctx)) for _ in range(400)}
        self.assertEqual(seen, {1, 2, 3, 4, 5})

    def test_randint_reversed_range_is_normalised(self):
        ctx = make_ctx(seed=4)
        values = [int(bomb.render_template("{randint:5-1}", ctx)) for _ in range(400)]
        self.assertEqual({min(values), max(values)}, {1, 5})
        for v in values:
            with self.subTest(v=v):
                self.assertTrue(1 <= v <= 5)

    def test_randint_single_value(self):
        self.assertEqual(bomb.render_template("{randint:7-7}", make_ctx()), "7")
        self.assertEqual(bomb.render_template("{randint:-3--3}", make_ctx()), "-3")

    def test_randint_negative_range(self):
        ctx = make_ctx(seed=5)
        values = [int(bomb.render_template("{randint:-3-3}", ctx)) for _ in range(400)]
        self.assertEqual({min(values), max(values)}, {-3, 3})

    def test_randint_separators(self):
        for tpl in ("{randint:1~3}", "{randint:1,3}"):
            with self.subTest(tpl=tpl):
                ctx = make_ctx(seed=6)
                values = {int(bomb.render_template(tpl, ctx)) for _ in range(300)}
                self.assertEqual(values, {1, 2, 3})

    def test_randint_bad_arg_keeps_token(self):
        self.assertEqual(bomb.render_template("{randint:abc}", make_ctx()), "{randint:abc}")
        self.assertEqual(bomb.render_template("{randint:}", make_ctx()), "{randint:}")

    def test_same_seed_same_output(self):
        a = [bomb.render_template("{rand:a|b|c}{randint:1-9}", make_ctx(seed=99)) for _ in range(5)]
        b = [bomb.render_template("{rand:a|b|c}{randint:1-9}", make_ctx(seed=99)) for _ in range(5)]
        self.assertEqual(a, b)


class PoolTokenTests(unittest.TestCase):
    def setUp(self):
        self.pools = [["x1", "x2"], ["p1", "p2"], ["z1"]]

    def test_pool_defaults_to_first_pool(self):
        ctx = make_ctx(pools=self.pools)
        seen = {bomb.render_template("{pool}", ctx) for _ in range(100)}
        self.assertEqual(seen, {"x1", "x2"})

    def test_pool1_is_first_pool(self):
        ctx = make_ctx(pools=self.pools)
        seen = {bomb.render_template("{pool1}", ctx) for _ in range(100)}
        self.assertEqual(seen, {"x1", "x2"})

    def test_pool2_third_and_out_of_range(self):
        ctx = make_ctx(pools=self.pools)
        seen2 = {bomb.render_template("{pool2}", ctx) for _ in range(100)}
        self.assertEqual(seen2, {"p1", "p2"})
        self.assertEqual(bomb.render_template("{pool3}", ctx), "z1")
        self.assertEqual(bomb.render_template("{pool9}", ctx), "{pool9}")
        self.assertEqual(bomb.render_template("{pool0}", ctx), "{pool0}")

    def test_pool_without_pools_keeps_token(self):
        self.assertEqual(bomb.render_template("{pool}", make_ctx(pools=[])), "{pool}")
        self.assertEqual(bomb.render_template("{pool2}", make_ctx(pools=[])), "{pool2}")

    def test_non_numeric_pool_suffix_keeps_token(self):
        self.assertEqual(bomb.render_template("{poolx}", make_ctx(pools=self.pools)), "{poolx}")

    def test_empty_pool_group_keeps_token(self):
        ctx = make_ctx(pools=[[], ["p1"]])
        self.assertEqual(bomb.render_template("{pool}", ctx), "{pool}")
        self.assertEqual(bomb.render_template("{pool2}", ctx), "p1")


class EscapingTests(unittest.TestCase):
    def test_double_braces(self):
        cases = [
            ("{{", "{"),
            ("}}", "}"),
            ("{{}}", "{}"),
            ("{{n}}", "{n}"),
            ("a{{b}}c", "a{b}c"),
            ("{{{{", "{{"),
            ("}}}}", "}}"),
        ]
        for tpl, want in cases:
            with self.subTest(tpl=tpl):
                self.assertEqual(bomb.render_template(tpl, make_ctx()), want)

    def test_escaped_token_is_not_rendered(self):
        self.assertEqual(bomb.render_template("{{n}}-{n}", make_ctx(5)), "{n}-5")

    def test_nested_braces_do_not_eat_content(self):
        for tpl in ("x{a{b}c}y", "{a{b}}", "{n:{total}}"):
            with self.subTest(tpl=tpl):
                got = bomb.render_template(tpl, make_ctx())
                # {b} / {total} 是独立 token；大括号本身不被吃掉
                self.assertIn("{", got)
        self.assertEqual(bomb.render_template("x{a{b}c}y", make_ctx()), "x{a{b}c}y")


class UnknownTokenTests(unittest.TestCase):
    def test_unknown_token_preserved(self):
        self.assertEqual(bomb.render_template("{nope}", make_ctx()), "{nope}")
        self.assertEqual(bomb.render_template("{Nope}", make_ctx()), "{Nope}")
        self.assertEqual(bomb.render_template("a{weird} b", make_ctx()), "a{weird} b")

    def test_warns_once_per_name(self):
        ctx = make_ctx()
        with self.assertLogs(bomb.log, level="WARNING") as cm:
            out = bomb.render_template("{nope}{nope}", ctx)
        self.assertEqual(out, "{nope}{nope}")
        self.assertEqual(len(cm.records), 1)
        self.assertIn("nope", ctx._warned)
        with self.assertNoLogs(bomb.log, level="WARNING"):
            bomb.render_template("{nope}", ctx)

    def test_non_token_braces_untouched(self):
        self.assertEqual(bomb.render_template("{}", make_ctx()), "{}")
        self.assertEqual(bomb.render_template("{1abc}", make_ctx()), "{1abc}")


class RenderMiscTests(unittest.TestCase):
    def test_none_and_empty(self):
        self.assertEqual(bomb.render_template(None, make_ctx()), "")
        self.assertEqual(bomb.render_template("", make_ctx()), "")

    def test_mixed_template(self):
        ctx = make_ctx(7, 20)
        self.assertEqual(
            bomb.render_template("{n}/{total} @ {date}", ctx), "7/20 @ 2026-12-09"
        )

    def test_plain_text_untouched(self):
        self.assertEqual(bomb.render_template("没有占位符", make_ctx()), "没有占位符")


class ApplyVaryTests(unittest.TestCase):
    def test_index_one_never_changes(self):
        for mode in bomb.VARY_MODES:
            for seed in range(5):
                with self.subTest(mode=mode, seed=seed):
                    self.assertEqual(
                        bomb.apply_vary("原始文本", mode, random.Random(seed), 1), "原始文本"
                    )

    def test_index_zero_and_negative_never_change(self):
        for mode in bomb.VARY_MODES:
            for index in (0, -1, -5):
                with self.subTest(mode=mode, index=index):
                    self.assertEqual(
                        bomb.apply_vary("abc", mode, random.Random(0), index), "abc"
                    )

    def test_none_mode_never_changes(self):
        for index in range(1, 20):
            with self.subTest(index=index):
                self.assertEqual(bomb.apply_vary("abc", "none", random.Random(index), index), "abc")
                self.assertEqual(bomb.apply_vary("abc", None, random.Random(index), index), "abc")

    def test_space_adds_only_spaces(self):
        for seed in range(20):
            with self.subTest(seed=seed):
                out = bomb.apply_vary("abcdef", "space", random.Random(seed), 3)
                self.assertTrue(out.startswith("abcdef"))
                added = len(out) - len("abcdef")
                self.assertIn(added, (1, 2))
                self.assertEqual(out.rstrip(" "), "abcdef")
                self.assertNotIn(ZWSP, out)

    def test_zwj_inserts_exactly_one_zwsp(self):
        for seed in range(20):
            with self.subTest(seed=seed):
                out = bomb.apply_vary("abcdef", "zwj", random.Random(seed), 3)
                self.assertEqual(out.count(ZWSP), 1)
                self.assertEqual(out.replace(ZWSP, ""), "abcdef")
                self.assertEqual(len(out), len("abcdef") + 1)

    def test_both_does_both(self):
        for seed in range(20):
            with self.subTest(seed=seed):
                out = bomb.apply_vary("abcdef", "both", random.Random(seed), 3)
                self.assertEqual(out.count(ZWSP), 1)
                body = out.replace(ZWSP, "")
                self.assertTrue(body.startswith("abcdef"))
                self.assertIn(len(body) - len("abcdef"), (1, 2))
                self.assertEqual(body.rstrip(" "), "abcdef")

    def test_empty_text(self):
        for mode in bomb.VARY_MODES:
            self.assertEqual(bomb.apply_vary("", mode, random.Random(0), 5), "")

    def test_unknown_mode_is_noop(self):
        self.assertEqual(bomb.apply_vary("abc", "xyz", random.Random(0), 5), "abc")
        self.assertEqual(bomb.apply_vary("abc", "", random.Random(0), 5), "abc")

    def test_mode_is_case_insensitive(self):
        out = bomb.apply_vary("abcdef", "SPACE", random.Random(1), 3)
        self.assertTrue(out.startswith("abcdef"))
        self.assertGreater(len(out), len("abcdef"))

    def test_deterministic_for_same_seed(self):
        a = bomb.apply_vary("abcdef", "both", random.Random(42), 4)
        b = bomb.apply_vary("abcdef", "both", random.Random(42), 4)
        self.assertEqual(a, b)

    def test_single_char_text(self):
        out = bomb.apply_vary("x", "zwj", random.Random(0), 2)
        self.assertEqual(out.count(ZWSP), 1)
        self.assertEqual(out.replace(ZWSP, ""), "x")


if __name__ == "__main__":
    unittest.main()
