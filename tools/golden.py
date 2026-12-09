#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""黄金对照：同一组参数分别喂给 Python 版与 Rust 版，比较 --dry-run 的完整输出。

用法（Windows 侧）：
    python tools/golden.py

比对前会做三处归一化，避免无意义的差异：
  1. 丢掉含「日志：」的行（每次路径都不同）；
  2. 把版本号 v2.3 / v3.0 统一成 vX；
  3. 去掉所有引号字符（Python repr 用单引号，Rust Debug 用双引号）。

退出码非 0 表示有差异。
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PY_SRC = ROOT / "轰炸.py"
RS_EXE_ROOT = ROOT / "轰炸-rs.exe"
RS_EXE_BUILD = ROOT / "rs" / "target" / "release" / "bomb.exe"
RS_EXE = RS_EXE_ROOT if RS_EXE_ROOT.exists() else RS_EXE_BUILD


def normalize(text: str, exe_name: str) -> list[str]:
    out: list[str] = []
    for line in text.replace("\r\n", "\n").split("\n"):
        if "日志：" in line:
            continue
        if "v2.3" in line or "v3.0" in line:
            line = line.replace("v2.3", "vX").replace("v3.0", "vX")
        line = line.replace('"', "").replace("'", "")
        out.append(line.rstrip())
    while out and not out[-1]:
        out.pop()
    return out


def run(cmd: list[str]) -> tuple[int, str]:
    proc = subprocess.run(
        cmd,
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
    )
    return proc.returncode, (proc.stdout or "") + (proc.stderr or "")


CASES: list[tuple[str, list[str]]] = [
    ("纯文本 3 条", ["-c", "固定内容", "-n", "3"]),
    ("序号模板", ["-c", "第 {n} 条 / {total}", "-n", "5"]),
    ("补零 {n:03d}", ["-c", "补零 {n:03d}", "-n", "12"]),
    ("宽度 {n:3}", ["-c", "宽度 {n:3}", "-n", "5"]),
    ("转义 {{n}}", ["-c", "要字面量 {{n}} 而不是 7", "-n", "2"]),
    ("未知占位符", ["-c", "保留 {nope} 原样", "-n", "2"]),
    ("字面量 {chat} 无会话名", ["-c", "发给 {chat}", "-n", "2"]),
    ("多段 + 权重", ["-c", "第一段\n---\n第二段", "--weights", "2,1", "-n", "7"]),
    ("按行拆分", ["-c", "甲\n乙\n丙", "--split-lines", "-n", "7"]),
    ("全 0 权重", ["-c", "a\n---\nb", "--weights", "0,0", "-n", "3"]),
    ("词库单行", ["-c", "取词 {pool}", "--pool", "示例-词库-a.txt", "-n", "3"]),
    ("间隔与抖动", ["-c", "x", "-n", "4", "-d", "5", "--jitter", "2"]),
    ("抖动大于间隔", ["-c", "x", "-n", "3", "-d", "1", "--jitter", "3"]),
    ("低间隔警告", ["-c", "x", "-n", "2", "-d", "0.5"]),
    ("组合发送键", ["-c", "x", "-n", "2", "--press-key", "ctrl+enter"]),
    ("目标+标题", ["-c", "x", "-n", "2", "--target", "wechat", "--title-contains", "文件传输助手"]),
    ("时段窗口", ["-c", "x", "-n", "2", "--window", "09:00-18:00"]),
    ("护栏关闭", ["-c", "x", "-n", "2", "--no-limits"]),
    ("不恢复剪贴板", ["-c", "x", "-n", "2", "--no-restore-clipboard"]),
    ("批量计划", ["--batch", "示例-联系人.txt", "--per-contact", "2", "-c", "嗨 {n}", "-n", "2"]),
    ("批量按人渲染", ["--batch", "示例-联系人.txt", "--per-contact", "3", "-c", "{chat} 你好", "-n", "3"]),
    ("空内容报错", ["-c", "   ", "-n", "2"]),
    ("条数 0 报错", ["-c", "x", "-n", "0"]),
    ("时段格式错误", ["-c", "x", "-n", "2", "--window", "9点-18点"]),
    ("无法解析的 target", ["-c", "x", "-n", "2", "--target", ""]),
]


def main() -> int:
    if not PY_SRC.exists():
        print(f"缺少 {PY_SRC}")
        return 2
    if not RS_EXE.exists():
        print(f"缺少 {RS_EXE}，先跑 cargo build --release -j 4")
        return 2

    failures = 0
    for name, args in CASES:
        base = ["--dry-run", "--preview", "20", "--no-save", "-y"] + args
        py_code, py_out = run([sys.executable, str(PY_SRC)] + base)
        rs_code, rs_out = run([str(RS_EXE)] + base)
        py_norm = normalize(py_out, "py")
        rs_norm = normalize(rs_out, "rs")

        same = py_norm == rs_norm and py_code == rs_code
        if same:
            print(f"  ✓ {name}")
            continue
        failures += 1
        print(f"  ✗ {name}")
        if py_code != rs_code:
            print(f"      退出码：Python={py_code} Rust={rs_code}")
        if py_norm != rs_norm:
            import difflib

            diff = list(
                difflib.unified_diff(
                    py_norm, rs_norm, fromfile="python", tofile="rust", lineterm=""
                )
            )
            for line in diff[:24]:
                print(f"      {line}")

    total = len(CASES)
    print(f"\n黄金对照：{total - failures}/{total} 一致")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
