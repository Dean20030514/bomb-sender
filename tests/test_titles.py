"""窗口标题匹配 / 排除 / 主窗口判定。"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class SplitPatternsTests(unittest.TestCase):
    def test_split_and_strip(self):
        self.assertEqual(bomb.split_patterns("张三, 李四 ,,王五"), ["张三", "李四", "王五"])
        self.assertEqual(bomb.split_patterns(""), [])
        self.assertEqual(bomb.split_patterns("   "), [])
        self.assertEqual(bomb.split_patterns(None), [])


class TitleMatchesTests(unittest.TestCase):
    def test_substring(self):
        cases = [
            ("文件传输助手 - 微信", ["文件传输助手"], True),
            ("张三 - 微信", ["张三"], True),
            ("张三 - 微信", ["李四"], False),
            ("张三 - 微信", ["李四", "张三"], True),
            ("群聊(8)", ["群聊"], True),
        ]
        for title, pats, want in cases:
            with self.subTest(title=title, pats=pats):
                self.assertIs(bomb.title_matches(title, pats), want)

    def test_case_insensitive(self):
        cases = [
            ("WeChat File Helper", ["wechat"], True),
            ("wechat file helper", ["WECHAT"], True),
            ("ABC", ["abc"], True),
            ("ABC", ["xyz"], False),
        ]
        for title, pats, want in cases:
            with self.subTest(title=title, pats=pats):
                self.assertIs(bomb.title_matches(title, pats), want)

    def test_regex_prefix(self):
        self.assertIs(bomb.title_matches("张三", ["re:^张"]), True)
        self.assertIs(bomb.title_matches("张三", ["re:^李"]), False)
        self.assertIs(bomb.title_matches("wechat", ["re:^WE"]), True)  # IGNORECASE
        self.assertIs(bomb.title_matches("张三-微信", ["re:微信$"]), True)
        self.assertIs(bomb.title_matches("a1b2", ["re:\\d"]), True)
        # re: 前缀大小写不敏感
        self.assertIs(bomb.title_matches("abc", ["RE:^A"]), True)

    def test_invalid_regex_is_ignored_not_raised(self):
        self.assertIs(bomb.title_matches("abc", ["re:["]), False)
        self.assertIs(bomb.title_matches("abc", ["re:(", "abc"]), True)
        self.assertIs(bomb.title_matches("abc", ["re:*bad"]), False)

    def test_empty_patterns_always_match(self):
        for pats in ([], (), None, ""):
            with self.subTest(pats=pats):
                self.assertIs(bomb.title_matches("任意标题", pats), True)
        # 标量空串被 split_patterns 拆成 [] ，因此线上不会出现 [""]
        self.assertEqual(bomb.split_patterns(""), [])
        # 显式传 [""] 时没有模式能命中（空模式被跳过）
        self.assertIs(bomb.title_matches("任意标题", [""]), False)

    def test_empty_title(self):
        self.assertIs(bomb.title_matches("", ["张三"]), False)
        self.assertIs(bomb.title_matches(None, ["张三"]), False)
        self.assertIs(bomb.title_matches(None, []), True)

    def test_full_width_untouched(self):
        self.assertIs(bomb.title_matches("张三（本人）", ["张三"]), True)


class TitleExcludedTests(unittest.TestCase):
    def test_empty_patterns_never_exclude(self):
        for pats in ([], (), None, ""):
            with self.subTest(pats=pats):
                self.assertIs(bomb.title_excluded("任意标题", pats), False)

    def test_substring_and_case(self):
        cases = [
            ("微信 - 家庭群", ["家庭群"], True),
            ("微信 - 家庭群", ["工作群"], False),
            ("WeChat Group", ["group"], True),
            ("WeChat Group", ["GROUP"], True),
        ]
        for title, pats, want in cases:
            with self.subTest(title=title, pats=pats):
                self.assertIs(bomb.title_excluded(title, pats), want)

    def test_regex_prefix(self):
        self.assertIs(bomb.title_excluded("老板 - 微信", ["re:老板"]), True)
        self.assertIs(bomb.title_excluded("同事 - 微信", ["re:老板"]), False)
        self.assertIs(bomb.title_excluded("a", ["RE:^A"]), True)

    def test_invalid_regex_is_swallowed(self):
        self.assertIs(bomb.title_excluded("abc", ["re:["]), False)
        self.assertIs(bomb.title_excluded("abc", ["re:[", "abc"]), True)

    def test_empty_title(self):
        self.assertIs(bomb.title_excluded("", ["张三"]), False)
        self.assertIs(bomb.title_excluded(None, ["张三"]), False)


class IsMainWindowTests(unittest.TestCase):
    def test_bare_client_titles(self):
        for title in ("微信", "WeChat", "wechat", "Weixin", "QQ", "qq", "QQNT", "腾讯QQ"):
            with self.subTest(title=title):
                self.assertIs(bomb.is_main_window(title), True)

    def test_whitespace_variants(self):
        for title in (" 微信", "微信 ", "  微信  ", "微 信", " We Chat ", "Q Q"):
            with self.subTest(title=title):
                self.assertIs(bomb.is_main_window(title), True)

    def test_chat_titles_are_not_main_window(self):
        for title in ("张三", "文件传输助手", "文件传输助手 - 微信", "张三 - 微信",
                      "群聊(8)", "老板(2条新消息)", "", "微信 张三"):
            with self.subTest(title=title):
                self.assertIs(bomb.is_main_window(title), False)

    def test_none_title(self):
        self.assertIs(bomb.is_main_window(None), False)
        self.assertIs(bomb.is_main_window(None, None), False)

    def test_class_argument_path(self):
        self.assertIs(bomb.is_main_window("", "WeChatMainWindow"), True)
        self.assertIs(bomb.is_main_window("", "mmui::MainWindow"), True)
        self.assertIs(bomb.is_main_window("", "MMUI::MAINWINDOW"), True)
        self.assertIs(bomb.is_main_window("张三", "mmui::ChatSingleWindow"), False)
        self.assertIs(bomb.is_main_window("张三", "Notepad"), False)
        self.assertIs(bomb.is_main_window("张三", ""), False)
        # 类名判据只在标题没命中时起作用，命中标题时依旧 True
        self.assertIs(bomb.is_main_window("微信", "mmui::ChatSingleWindow"), True)


if __name__ == "__main__":
    unittest.main()
