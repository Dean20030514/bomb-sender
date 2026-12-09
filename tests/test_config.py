"""_coerce_like / Config 存取往返。

所有写文件的操作都指向 TemporaryDirectory，跑完证明项目目录没多出东西。
"""

import dataclasses
import io
import json
import os
import pathlib
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class CoerceLikeTests(unittest.TestCase):
    def test_bool_strings(self):
        cases = [
            ("false", False),
            ("FALSE", False),
            (" False ", False),
            ("0", False),
            ("no", False),
            ("off", False),
            ("", False),
            ("随便什么", False),
            ("1", True),
            ("true", True),
            ("TRUE", True),
            ("yes", True),
            ("y", True),
            ("on", True),
            ("是", True),
        ]
        for value, want in cases:
            with self.subTest(value=value):
                self.assertIs(bomb._coerce_like(True, value), want)
                self.assertIs(bomb._coerce_like(False, value), want)

    def test_historical_bug_false_stays_false(self):
        # 旧实现用 bool("false") -> True，v2.3 说修好了
        self.assertIs(bomb._coerce_like(True, "false"), False)
        self.assertIs(bomb._coerce_like(False, "FALSE"), False)

    def test_bool_non_string(self):
        cases = [(1, True), (0, False), (2.5, True), (0.0, False), ([], False), (["x"], True)]
        for value, want in cases:
            with self.subTest(value=value):
                self.assertIs(bomb._coerce_like(True, value), want)

    def test_int(self):
        cases = [("12", 12), (12, 12), (3.9, 3), ("3.9", 3), ("-4", -4), (" 7 ", 7), (True, 1)]
        for value, want in cases:
            with self.subTest(value=value):
                self.assertEqual(bomb._coerce_like(7, value), want)
                self.assertIsInstance(bomb._coerce_like(7, value), int)

    def test_int_bad_value_raises(self):
        # load_config 用 try/except 兜住，这里只确认语义
        with self.assertRaises(ValueError):
            bomb._coerce_like(7, "abc")

    def test_float(self):
        cases = [("1.5", 1.5), (2, 2.0), ("1e3", 1000.0), (" 0.25 ", 0.25)]
        for value, want in cases:
            with self.subTest(value=value):
                got = bomb._coerce_like(1.0, value)
                self.assertAlmostEqual(got, want, places=12)
                self.assertIsInstance(got, float)

    def test_str(self):
        cases = [(5, "5"), (None, "None"), (True, "True"), ("x", "x")]
        for value, want in cases:
            with self.subTest(value=value):
                self.assertEqual(bomb._coerce_like("", value), want)

    def test_unknown_old_type_returned_as_is(self):
        self.assertEqual(bomb._coerce_like(None, "x"), "x")
        self.assertEqual(bomb._coerce_like([], 3), 3)
        marker = object()
        self.assertIs(bomb._coerce_like(None, marker), marker)


class ConfigFieldTests(unittest.TestCase):
    def test_transient_fields_are_real_fields(self):
        names = {f.name for f in dataclasses.fields(bomb.Config)}
        self.assertEqual(len(bomb._TRANSIENT_FIELDS), len(set(bomb._TRANSIENT_FIELDS)))
        for key in bomb._TRANSIENT_FIELDS:
            with self.subTest(key=key):
                self.assertIn(key, names)

    def test_defaults_are_sane(self):
        cfg = bomb.Config()
        self.assertEqual(cfg.count, 10)
        self.assertAlmostEqual(cfg.delay, 3.0)
        self.assertAlmostEqual(cfg.jitter, 1.0)
        self.assertEqual(cfg.press_key, "enter")
        self.assertEqual(cfg.vary, "none")
        self.assertTrue(cfg.restore_clipboard)


class ConfigFileTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._real_config_path = bomb.CONFIG_PATH
        cls._real_config_existed = cls._real_config_path.exists()
        cls._real_log_dir_existed = bomb.LOG_DIR.exists()

    def _patched(self, base):
        cfg_path = base / "sender_config.json"
        return (
            mock.patch.object(bomb, "CONFIG_PATH", cfg_path),
            mock.patch.object(bomb, "BASE_DIR", base),
            mock.patch.object(bomb, "LOG_DIR", base / "logs"),
        )

    def test_round_trip_excludes_transient_fields(self):
        leftover = None
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            cfg_path = base / "sender_config.json"
            leftover = cfg_path
            p_cfg, p_base, p_log = self._patched(base)
            with p_cfg, p_base, p_log:
                self.assertEqual(bomb.CONFIG_PATH, cfg_path)
                cfg = bomb.Config(
                    content="你好 {n}", count=7, delay=4.5, jitter=1.25,
                    press_key="ctrl+enter", target="wechat", title_contains="张三",
                    vary="space", seed=42, restore_clipboard=False,
                    max_per_hour=11, max_per_day=22, max_per_chat_hour=33,
                    dry_run=True, skip_confirm=True, preview=3,
                    batch="x.txt", resume=True, state="s.json",
                    allow_multi=True, save_config=False,
                )
                bomb.save_config(cfg)
                self.assertTrue(cfg_path.is_file(), "配置应写进被 patch 的临时目录")

                data = json.loads(cfg_path.read_text(encoding="utf-8"))
                for key in bomb._TRANSIENT_FIELDS:
                    with self.subTest(transient=key):
                        self.assertNotIn(key, data)
                self.assertEqual(data["content"], "你好 {n}")
                self.assertEqual(data["count"], 7)
                self.assertAlmostEqual(data["delay"], 4.5)
                self.assertFalse(data["restore_clipboard"])

                # 非瞬时字段逐个往返
                back = bomb.load_config()
                for f in dataclasses.fields(bomb.Config):
                    if f.name in bomb._TRANSIENT_FIELDS:
                        continue
                    with self.subTest(field=f.name):
                        self.assertEqual(getattr(back, f.name), getattr(cfg, f.name))
                # 瞬时字段回到默认值，不会被配置文件带回来
                defaults = bomb.Config()
                for key in bomb._TRANSIENT_FIELDS:
                    with self.subTest(transient=key):
                        self.assertEqual(getattr(back, key), getattr(defaults, key))

            # patch 结束：指向已恢复
            self.assertEqual(bomb.CONFIG_PATH, self._real_config_path)
        # TemporaryDirectory 退出后文件随之消失，证明本用例没在别处落盘
        self.assertFalse(leftover.exists())

    def test_load_coerces_string_values(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            cfg_path = base / "sender_config.json"
            cfg_path.write_text(
                json.dumps({"restore_clipboard": "false", "lock_window": "off",
                            "count": "12", "delay": "2.5", "vary": "space",
                            "press_key": "ctrl+enter"}, ensure_ascii=False),
                encoding="utf-8",
            )
            p_cfg, p_base, p_log = self._patched(base)
            with p_cfg, p_base, p_log:
                cfg = bomb.load_config()
            self.assertFalse(cfg.restore_clipboard)
            self.assertFalse(cfg.lock_window)
            self.assertEqual(cfg.count, 12)
            self.assertIsInstance(cfg.count, int)
            self.assertAlmostEqual(cfg.delay, 2.5)
            self.assertEqual(cfg.vary, "space")
            self.assertEqual(cfg.press_key, "ctrl+enter")

    def test_missing_file_gives_defaults(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            p_cfg, p_base, p_log = self._patched(base)
            with p_cfg, p_base, p_log:
                self.assertEqual(bomb.load_config(), bomb.Config())
                self.assertFalse((base / "sender_config.json").exists())

    def test_corrupt_json_gives_defaults(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            cfg_path = base / "sender_config.json"
            cfg_path.write_text("{ 这不是 json", encoding="utf-8")
            p_cfg, p_base, p_log = self._patched(base)
            with p_cfg, p_base, p_log, redirect_stdout(io.StringIO()) as out:
                cfg = bomb.load_config()
            self.assertEqual(cfg, bomb.Config())
            self.assertIn("配置文件读取失败", out.getvalue())

    def test_unknown_keys_and_bad_values_are_ignored(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            cfg_path = base / "sender_config.json"
            cfg_path.write_text(
                json.dumps({"nonexistent_field": 1, "count": "abc", "delay": 6}), encoding="utf-8"
            )
            p_cfg, p_base, p_log = self._patched(base)
            with p_cfg, p_base, p_log:
                cfg = bomb.load_config()
            self.assertFalse(hasattr(cfg, "nonexistent_field"))
            self.assertEqual(cfg.count, 10)          # 转换失败 -> 保留默认
            self.assertAlmostEqual(cfg.delay, 6.0)   # int -> float

    def test_save_config_swallows_unwritable_path(self):
        # 父目录不存在时写盘会抛异常，save_config 必须只记 warning 不往外冒
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            bad = base / "no_such_dir" / "deeper" / "sender_config.json"
            with mock.patch.object(bomb, "CONFIG_PATH", bad), \
                    mock.patch.object(bomb, "BASE_DIR", base), \
                    mock.patch.object(bomb, "LOG_DIR", base / "logs"):
                bomb.save_config(bomb.Config(content="x"))
                self.assertFalse(bad.exists())
                self.assertFalse(bad.parent.exists())
            self.assertEqual(bomb.CONFIG_PATH, self._real_config_path)

    def test_zz_project_dir_untouched(self):
        # 放在最后：确认上面这些用例没在项目目录留下文件
        self.assertEqual(self._real_config_path.exists(), self._real_config_existed,
                         f"项目目录里不该多出 {self._real_config_path}")
        self.assertEqual(bomb.LOG_DIR.exists(), self._real_log_dir_existed)


if __name__ == "__main__":
    unittest.main()
