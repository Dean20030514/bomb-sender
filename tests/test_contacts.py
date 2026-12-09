"""load_contacts 联系人列表解析。"""

import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _load import bomb  # noqa: E402


class LoadContactsTests(unittest.TestCase):
    def write(self, base, name, text, encoding="utf-8"):
        path = base / name
        path.write_text(text, encoding=encoding)
        return path

    def test_plain_lines_and_blank_lines(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.txt", "张三\n\n  \n李四\n")
            self.assertEqual(bomb.load_contacts(str(path)), ["张三", "李四"])

    def test_comments_are_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(
                pathlib.Path(td), "c.txt",
                "# 这是注释\n张三\n  # 缩进的注释也算\n李四\n",
            )
            self.assertEqual(bomb.load_contacts(str(path)), ["张三", "李四"])

    def test_csv_first_column(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.csv", "张三,备注A\n李四,备注B\n")
            self.assertEqual(bomb.load_contacts(str(path)), ["张三", "李四"])

    def test_quoted_names(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.csv", '"王五"\n"赵六",备注\n')
            self.assertEqual(bomb.load_contacts(str(path)), ["王五", "赵六"])

    def test_whitespace_trimmed(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.txt", "  张三  \n\t李四\t\n")
            self.assertEqual(bomb.load_contacts(str(path)), ["张三", "李四"])

    def test_duplicates_removed_keeping_first_order(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.txt", "张三\n李四\n张三\n  张三  \n李四,备注\n")
            self.assertEqual(bomb.load_contacts(str(path)), ["张三", "李四"])

    def test_separator_only_lines_are_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.csv", ",\n,备注\n张三\n")
            self.assertEqual(bomb.load_contacts(str(path)), ["张三"])

    def test_bom_is_stripped(self):
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.txt", "张三\n李四\n", encoding="utf-8-sig")
            names = bomb.load_contacts(str(path))
            self.assertEqual(names, ["张三", "李四"])
            self.assertFalse(names[0].startswith("\ufeff"))

    def test_empty_and_comment_only_files(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            self.assertEqual(bomb.load_contacts(str(self.write(base, "a.txt", ""))), [])
            self.assertEqual(
                bomb.load_contacts(str(self.write(base, "b.txt", "# only\n\n"))), []
            )

    def test_missing_file_raises(self):
        with tempfile.TemporaryDirectory() as td:
            with self.assertRaises(FileNotFoundError):
                bomb.load_contacts(str(pathlib.Path(td) / "nope.txt"))

    def test_relative_path_resolves_against_base_dir(self):
        with tempfile.TemporaryDirectory() as td:
            base = pathlib.Path(td)
            self.write(base, "c.txt", "张三\n")
            with mock.patch.object(bomb, "BASE_DIR", base):
                self.assertEqual(bomb.load_contacts("c.txt"), ["张三"])
                self.assertEqual(bomb.load_contacts("./c.txt"), ["张三"])

    def test_quoted_csv_field_containing_comma(self):
        # BUG: 文档写「也接受 CSV（取第一列）」，但实现是裸的 raw.split(",")[0]，
        # 引号里的逗号也被当成分隔符：
        #   一行 '"张,三",备注' 实际得到 "张"（",三" 被丢掉），
        # CSV 语义下第一列应是 "张,三"。
        with tempfile.TemporaryDirectory() as td:
            path = self.write(pathlib.Path(td), "c.csv", '"张,三",备注\n李四\n')
            self.assertEqual(bomb.load_contacts(str(path)), ["张,三", "李四"])


if __name__ == "__main__":
    unittest.main()
