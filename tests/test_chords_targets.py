"""parse_chord / describe_chord / target_processes。"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class ParseChordTests(unittest.TestCase):
    def test_normalises_case_and_space(self):
        cases = [
            ("enter", ["enter"]),
            ("Enter", ["enter"]),
            ("  ENTER  ", ["enter"]),
            ("\tEnter\n", ["enter"]),
            ("ctrl+enter", ["ctrl", "enter"]),
            ("Ctrl+Enter", ["ctrl", "enter"]),
            ("CTRL + ENTER", ["ctrl", "enter"]),
            ("ctrl + shift + enter", ["ctrl", "shift", "enter"]),
            ("alt+s", ["alt", "s"]),
        ]
        for spec, want in cases:
            with self.subTest(spec=spec):
                self.assertEqual(bomb.parse_chord(spec), want)

    def test_empty_and_plus_only_falls_back_to_enter(self):
        for spec in ("", "   ", "\t", "+", "++", " + + ", None):
            with self.subTest(spec=spec):
                self.assertEqual(bomb.parse_chord(spec), ["enter"])

    def test_stray_plus_does_not_produce_empty_parts(self):
        cases = [
            ("+ctrl+", ["ctrl"]),
            ("ctrl++enter", ["ctrl", "enter"]),
            ("+++enter+++", ["enter"]),
        ]
        for spec, want in cases:
            with self.subTest(spec=spec):
                self.assertEqual(bomb.parse_chord(spec), want)

    def test_unknown_key_names_pass_through(self):
        # 解析层只切分，不校验键名（校验发生在 WinBackend._vk）
        self.assertEqual(bomb.parse_chord("hyper+q"), ["hyper", "q"])
        self.assertEqual(bomb.parse_chord("不存在的键"), ["不存在的键"])
        self.assertEqual(bomb.parse_chord("F12"), ["f12"])

    def test_single_char_and_digits(self):
        self.assertEqual(bomb.parse_chord("a"), ["a"])
        self.assertEqual(bomb.parse_chord("ctrl+v"), ["ctrl", "v"])


class DescribeChordTests(unittest.TestCase):
    def test_upper_cases_multi_char_keys_only(self):
        cases = [
            (["enter"], "ENTER"),
            (["ctrl", "enter"], "CTRL+ENTER"),
            (["alt", "s"], "ALT+s"),
            (["ctrl", "shift", "f12"], "CTRL+SHIFT+F12"),
            (["a"], "a"),
            ([], ""),
        ]
        for keys, want in cases:
            with self.subTest(keys=keys):
                self.assertEqual(bomb.describe_chord(keys), want)

    def test_round_trip_with_parse_chord(self):
        for spec in ("enter", "ctrl+enter", "alt+s", "shift+enter", "ctrl+shift+f5"):
            with self.subTest(spec=spec):
                back = bomb.parse_chord(bomb.describe_chord(bomb.parse_chord(spec)))
                self.assertEqual(back, bomb.parse_chord(spec))


class TargetProcessTests(unittest.TestCase):
    def test_aliases(self):
        wechat = {"weixin.exe", "wechat.exe"}
        qq = {"qq.exe", "qqnt.exe", "qqsclauncher.exe"}
        cases = [
            ("wechat", wechat),
            ("WeChat", wechat),
            ("  WECHAT  ", wechat),
            ("weixin", wechat),
            ("微信", wechat),
            ("qq", qq),
            ("QQ", qq),
            ("qqnt", qq),
            ("QQNT", qq),
        ]
        for spec, want in cases:
            with self.subTest(spec=spec):
                self.assertEqual(bomb.target_processes(spec), want)

    def test_custom_comma_list(self):
        self.assertEqual(bomb.target_processes("a.exe,b.exe"), {"a.exe", "b.exe"})
        self.assertEqual(bomb.target_processes("A.EXE , B.EXE"), {"a.exe", "b.exe"})
        self.assertEqual(bomb.target_processes("a.exe,,b.exe"), {"a.exe", "b.exe"})
        self.assertEqual(bomb.target_processes(" 钉钉.exe "), {"钉钉.exe"})

    def test_empty_specs_give_empty_set(self):
        for spec in ("", "   ", ",", ",,", " , , ", None, "\t\n"):
            with self.subTest(spec=spec):
                self.assertEqual(bomb.target_processes(spec), set())

    def test_result_is_lowercase(self):
        self.assertEqual(bomb.target_processes("Foo.EXE"), {"foo.exe"})

    def test_comma_list_of_aliases_expands_aliases(self):
        # BUG: --target 的帮助写「wechat / qq / 自定义进程名（逗号分隔）」，
        # 但 "wechat,qq" 走进了自定义进程名分支，别名不展开：
        #   target_processes("wechat,qq") 实际得到 {"wechat", "qq"}
        # 这两个名字永远不等于真实进程名（weixin.exe / qq.exe），
        # 于是每次发送都抛「前台不是目标进程：…」，一条都发不出去。
        want = {"weixin.exe", "wechat.exe", "qq.exe", "qqnt.exe", "qqsclauncher.exe"}
        self.assertEqual(bomb.target_processes("wechat,qq"), want)


if __name__ == "__main__":
    unittest.main()
