#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
轰炸.py — 前台窗口自动发送器 v2.3

两种运行方式：
  1. 双击 轰炸.exe：默认打开图形面板（也可 --cli 走控制台问答）
  2. 源码运行：python 轰炸.py   （Windows 上零第三方依赖，全部走 ctypes）

用法：先登录微信/QQ，打开目标对话框并让输入框获得焦点，然后运行。
QQ 需设置为 Enter 发消息：QQ 设置 -> 会话窗口 -> Enter 键发送消息。
微信默认 Enter 发送、Ctrl+Enter 换行；若你改成了 Ctrl+Enter 发送，加 --press-key ctrl+enter。

使用须知：
  1. 仅用于本人设备上的自动化研究，以及经对方明确同意的通信测试；
  2. 高频发送可能触发送达限制或账号风控，发送间隔建议 >= 1 秒；
  3. 执行期间不要动鼠标键盘，紧急停止：F12 / 鼠标甩到屏幕左上角 / Ctrl+C。

v2.3 相对 v2.1 的变化：
  - 新增会话名/窗口标题校验（--title-contains），防在微信内部切错聊天窗口误发；
  - 发送后恢复用户原来的剪贴板内容（--no-restore-clipboard 可关）；
  - 发送键支持组合键（ctrl+enter / alt+s / shift+enter …）；
  - 内容模板：{n} {n:03d} {time} {date} {datetime} {rand:a|b|c} {randint:1-100} {uuid} {pool}；
  - 词库抽取（--pool）、多段内容权重轮换（--- 分隔）、重复文本微变异（--vary）；
  - 发送时段窗口（--window 09:00-18:00）；
  - 批量多目标（--batch 联系人.txt），带窗口标题校验与断点续跑；
  - 图形面板（tkinter，无第三方依赖）；
  - 单实例锁，避免两个进程同时抢键盘；
  - 修复配置文件里 "false" 被还原成 True 的布尔解析 bug。
"""

from __future__ import annotations

import argparse
import csv
import json
import logging
import os
import random
import re
import sys
import time
import uuid
from collections import deque
from dataclasses import asdict, dataclass, field
from datetime import datetime
from pathlib import Path
from typing import Callable, Dict, List, Optional, Sequence, Tuple

APP_NAME = "轰炸"
VERSION = "2.3"
MIN_PY = (3, 8)

FROZEN = bool(getattr(sys, "frozen", False))


def _app_dir() -> Path:
    """打包成 exe 后 __file__ 指向解压临时目录，必须改用 exe 自身所在目录。"""
    if FROZEN:
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


BASE_DIR = _app_dir()
CONFIG_PATH = BASE_DIR / "sender_config.json"
LOG_DIR = BASE_DIR / "logs"

IS_WIN = os.name == "nt"
IS_MAC = sys.platform == "darwin"

# Windows 虚拟键码
VK_F10, VK_F12, VK_ESC, VK_PAUSE_KEY = 0x79, 0x7B, 0x1B, 0x13
HOTKEY_TABLE = {
    "f10": VK_F10,
    "f12": VK_F12,
    "esc": VK_ESC,
    "pause": VK_PAUSE_KEY,
}

log = logging.getLogger(APP_NAME)


# ============================ 基础工具 ============================
def enable_utf8_console() -> None:
    """尽量避免 Windows 控制台 GBK 编码把中文输出变成乱码或抛异常。"""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")  # type: ignore[attr-defined]
        except Exception:
            pass


def fmt_duration(seconds: float) -> str:
    """秒 -> mm:ss / h:mm:ss"""
    seconds = max(0, int(round(seconds)))
    h, rem = divmod(seconds, 3600)
    m, s = divmod(rem, 60)
    return f"{h}:{m:02d}:{s:02d}" if h else f"{m:02d}:{s:02d}"


def ask(prompt: str, default: str = "") -> str:
    """带默认值与环境容错的 input。"""
    suffix = f" [{default}]" if default else ""
    try:
        raw = input(f"{prompt}{suffix}: ").strip()
    except (EOFError, KeyboardInterrupt):
        print()
        return default
    return raw or default


def ask_int(prompt: str, default: int, lo: int = 1, hi: int = 1_000_000) -> int:
    while True:
        raw = ask(prompt, str(default))
        try:
            value = int(raw)
        except ValueError:
            print(f"  ! 需要整数，收到 {raw!r}")
            continue
        if not lo <= value <= hi:
            print(f"  ! 取值范围 {lo} ~ {hi}，收到 {value}")
            continue
        return value


def ask_float(prompt: str, default: float, lo: float = 0.0, hi: float = 86400.0) -> float:
    while True:
        raw = ask(prompt, str(default))
        try:
            value = float(raw)
        except ValueError:
            print(f"  ! 需要数字，收到 {raw!r}")
            continue
        if not lo <= value <= hi:
            print(f"  ! 取值范围 {lo} ~ {hi}，收到 {value}")
            continue
        return value


def clamp(value: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, value))


# ============================ 依赖管理 ============================
def _in_virtualenv() -> bool:
    return bool(getattr(sys, "base_prefix", sys.prefix) != sys.prefix) or bool(
        os.environ.get("VIRTUAL_ENV") or os.environ.get("CONDA_PREFIX")
    )


def _pip_install(packages: List[str]) -> bool:
    import subprocess

    base = [sys.executable, "-m", "pip", "install", "--upgrade"]
    attempts = [base + packages]
    if not _in_virtualenv():
        attempts.append(base + ["--user"] + packages)

    for cmd in attempts:
        print("  $ " + " ".join(cmd[2:]))
        try:
            if subprocess.call(cmd) == 0:
                return True
        except Exception as exc:
            print(f"  ! 调用 pip 失败：{exc}")
    return False


def ensure_dependencies(auto_install: bool = False) -> None:
    """Windows 上走纯 ctypes 实现，零第三方依赖；其它平台检查 pyautogui/pyperclip。"""
    if IS_WIN:
        return

    missing = []
    for mod in ("pyautogui", "pyperclip"):
        try:
            __import__(mod)
        except Exception:
            missing.append(mod)

    if not missing:
        return

    print("\n【依赖检查】缺少以下库：" + "、".join(missing))
    if not auto_install:
        print("  安装命令：pip install " + " ".join(missing))
        choice = ask("现在自动安装？(y/N)", "n").lower()
        auto_install = choice in ("y", "yes", "是")
        if not auto_install:
            print("已退出。安装后重新运行即可。")
            sys.exit(1)
    print("正在安装…")
    if not _pip_install(missing):
        print("  ✗ pip 安装失败，请手动执行：pip install " + " ".join(missing))
        sys.exit(1)
    for mod in missing:
        try:
            __import__(mod)
        except Exception:
            print(f"  ✗ 安装后仍无法导入 {mod}")
            sys.exit(1)
    print("  ✓ 安装完成，继续运行。")


# ============================ 中止监视 ============================
class AbortWatcher:
    """多通道中止信号：F12/Esc 热键（Windows）、鼠标左上角 FailSafe、Ctrl+C。"""

    def __init__(self, hotkey: str = "f12") -> None:
        self.vk = HOTKEY_TABLE.get(hotkey.lower(), VK_F12)
        self.hotkey_name = hotkey.upper()
        self._user32 = None
        self._reason: Optional[str] = None
        if IS_WIN:
            try:
                import ctypes

                self._user32 = ctypes.WinDLL("user32", use_last_error=True)
                self._user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
                self._user32.GetAsyncKeyState.restype = ctypes.c_short
            except Exception:
                self._user32 = None

    @property
    def reason(self) -> Optional[str]:
        return self._reason

    def stop(self, reason: str) -> bool:
        if self._reason is None:
            self._reason = reason
        return True

    def reset(self) -> None:
        """清掉中止标记，供批量模式在下一个目标前重新开始。"""
        self._reason = None

    def poll(self) -> bool:
        """已请求中止返回 True。

        0x8000 = 当前按住；0x0001 = 自上次查询以来的按下边沿（能抓到快速点按）。
        """
        if self._reason is not None:
            return True
        if self._user32 is not None:
            try:
                state = self._user32.GetAsyncKeyState(self.vk) & 0xFFFF
                if state & 0x8001:
                    return self.stop(f"按下 {self.hotkey_name}")
            except Exception:
                self._user32 = None
        return False


class Sleeper:
    """可被中止信号打断的 sleep。"""

    def __init__(self, watcher: AbortWatcher, granularity: float = 0.05) -> None:
        self.watcher = watcher
        self.granularity = granularity

    def sleep(self, seconds: float) -> bool:
        """正常睡完返回 True，被中断返回 False。"""
        if seconds <= 0:
            return not self.watcher.poll()
        end = time.monotonic() + seconds
        while True:
            if self.watcher.poll():
                return False
            left = end - time.monotonic()
            if left <= 0:
                return True
            time.sleep(min(self.granularity, left))


# ============================ 按键名解析 ============================
def parse_chord(spec: str) -> List[str]:
    """'ctrl+enter' -> ['ctrl', 'enter']；'Enter' -> ['enter']；空 -> ['enter']。"""
    raw = (spec or "enter").strip().lower()
    if not raw:
        return ["enter"]
    parts = [p.strip() for p in raw.split("+") if p.strip()]
    return parts or ["enter"]


def describe_chord(keys: Sequence[str]) -> str:
    return "+".join(k.upper() if len(k) > 1 else k for k in keys)


# ============================ 输入后端 ============================
class FailSafe(Exception):
    """应急停止：鼠标被甩到屏幕左上角。"""


class WinBackend:
    """纯 ctypes 实现剪贴板与按键注入，打包后不需要任何第三方库。"""

    CF_TEXT = 1
    CF_UNICODETEXT = 13
    GMEM_MOVEABLE = 0x0002
    INPUT_KEYBOARD = 1
    KEYEVENTF_KEYUP = 0x0002
    KEYEVENTF_UNICODE = 0x0004
    VK_CONTROL = 0x11
    VK_SHIFT = 0x10
    VK_MENU = 0x12
    VK_V = 0x56
    MODIFIER_VKS = (VK_CONTROL, VK_SHIFT, VK_MENU)
    KEY_BY_NAME = {
        "enter": 0x0D, "return": 0x0D, "tab": 0x09, "space": 0x20,
        "esc": 0x1B, "escape": 0x1B, "backspace": 0x08, "delete": 0x2E,
        "del": 0x2E, "insert": 0x2D, "ins": 0x2D,
        "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
        "home": 0x24, "end": 0x23, "pgup": 0x21, "pgdn": 0x22,
        "ctrl": 0x11, "control": 0x11, "shift": 0x10, "alt": 0x12,
        "win": 0x5B, "apps": 0x5D,
        "f1": 0x70, "f2": 0x71, "f3": 0x72, "f4": 0x73, "f5": 0x74,
        "f6": 0x75, "f7": 0x76, "f8": 0x77, "f9": 0x78, "f10": 0x79,
        "f11": 0x7A, "f12": 0x7B,
    }

    def __init__(self) -> None:
        import ctypes
        from ctypes import wintypes

        self._ct = ctypes
        self._wt = wintypes
        self._user32 = ctypes.WinDLL("user32", use_last_error=True)
        self._k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        self._define_types()
        self._define_prototypes()

    def _define_types(self) -> None:
        ctypes, wintypes = self._ct, self._wt
        ptr = ctypes.c_size_t

        class KEYBDINPUT(ctypes.Structure):
            _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD),
                        ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD),
                        ("dwExtraInfo", ptr)]

        class MOUSEINPUT(ctypes.Structure):
            _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG),
                        ("mouseData", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
                        ("time", wintypes.DWORD), ("dwExtraInfo", ptr)]

        class HARDWAREINPUT(ctypes.Structure):
            _fields_ = [("uMsg", wintypes.DWORD), ("wParamL", wintypes.WORD),
                        ("wParamH", wintypes.WORD)]

        class _Union(ctypes.Union):
            _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT), ("hi", HARDWAREINPUT)]

        class INPUT(ctypes.Structure):
            _fields_ = [("type", wintypes.DWORD), ("u", _Union)]

        self.INPUT = INPUT
        self._sizeof_input = ctypes.sizeof(INPUT)

    def _define_prototypes(self) -> None:
        ctypes, wintypes = self._ct, self._wt
        u, k = self._user32, self._k32
        u.SendInput.argtypes = [wintypes.UINT, ctypes.c_void_p, ctypes.c_int]
        u.SendInput.restype = wintypes.UINT
        u.OpenClipboard.argtypes = [wintypes.HWND]
        u.OpenClipboard.restype = wintypes.BOOL
        u.CloseClipboard.restype = wintypes.BOOL
        u.EmptyClipboard.restype = wintypes.BOOL
        u.GetClipboardData.argtypes = [wintypes.UINT]
        u.GetClipboardData.restype = wintypes.HANDLE
        u.SetClipboardData.argtypes = [wintypes.UINT, wintypes.HANDLE]
        u.SetClipboardData.restype = wintypes.HANDLE
        u.EnumClipboardFormats.argtypes = [wintypes.UINT]
        u.EnumClipboardFormats.restype = wintypes.UINT
        u.GetCursorPos.argtypes = [ctypes.POINTER(wintypes.POINT)]
        u.GetCursorPos.restype = wintypes.BOOL
        u.GetDesktopWindow.restype = wintypes.HWND
        u.GetClipboardOwner.restype = wintypes.HWND
        u.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        u.GetClassNameW.restype = ctypes.c_int
        k.GetConsoleWindow.argtypes = []
        k.GetConsoleWindow.restype = wintypes.HWND
        k.GlobalAlloc.argtypes = [wintypes.UINT, ctypes.c_size_t]
        k.GlobalAlloc.restype = ctypes.c_void_p
        k.GlobalLock.argtypes = [ctypes.c_void_p]
        k.GlobalLock.restype = ctypes.c_void_p
        k.GlobalUnlock.argtypes = [ctypes.c_void_p]
        k.GlobalUnlock.restype = wintypes.BOOL
        k.GlobalFree.argtypes = [ctypes.c_void_p]
        k.GlobalFree.restype = ctypes.c_void_p

    # ---- 按键 ----
    def _vk(self, key: str) -> int:
        name = str(key).strip().lower()
        if name in self.KEY_BY_NAME:
            return self.KEY_BY_NAME[name]
        if len(name) == 1:
            return ord(name.upper())
        raise ValueError(f"不认识的按键名：{key!r}")

    def _send(self, events) -> None:
        ctypes = self._ct
        n = len(events)
        if not n:
            return
        arr = (self.INPUT * n)()
        for i, (vk, scan, flags) in enumerate(events):
            arr[i].type = self.INPUT_KEYBOARD
            arr[i].u.ki.wVk = vk
            arr[i].u.ki.wScan = scan
            arr[i].u.ki.dwFlags = flags
            arr[i].u.ki.time = 0
            arr[i].u.ki.dwExtraInfo = 0
        sent = self._user32.SendInput(
            n, ctypes.cast(arr, ctypes.c_void_p), self._sizeof_input
        )
        if sent != n:
            raise OSError(f"SendInput 注入 {sent}/{n} 个事件，错误码 {ctypes.get_last_error()}")

    def press(self, key: str) -> None:
        vk = self._vk(key)
        self._send([(vk, 0, 0)])
        time.sleep(0.008)
        self._send([(vk, 0, self.KEYEVENTF_KEYUP)])

    def chord(self, keys: Sequence[str]) -> None:
        """按下组合键。修饰键先按下，主键按一下，再逆序松开修饰键。"""
        vks = [self._vk(k) for k in keys]
        if not vks:
            return
        try:
            for vk in vks[:-1]:
                self._send([(vk, 0, 0)])
                time.sleep(0.012)
            self._send([(vks[-1], 0, 0)])
            time.sleep(0.012)
            self._send([(vks[-1], 0, self.KEYEVENTF_KEYUP)])
            time.sleep(0.012)
        finally:
            # 中途异常也要把修饰键松开，避免 Ctrl 卡住污染后续输入
            for vk in reversed(vks[:-1]):
                try:
                    self._send([(vk, 0, self.KEYEVENTF_KEYUP)])
                    time.sleep(0.012)
                except Exception:
                    pass

    def release_modifiers(self) -> None:
        """兜底：松开 Ctrl/Shift/Alt，防止中断时修饰键卡住。"""
        events = [(vk, 0, self.KEYEVENTF_KEYUP) for vk in self.MODIFIER_VKS]
        try:
            self._send(events)
        except Exception:
            pass

    def paste(self) -> None:
        self.chord(["ctrl", "v"])

    def type_text(self, text: str) -> None:
        events = []
        for ch in text:
            raw = ch.encode("utf-16-le")
            for i in range(0, len(raw), 2):
                scan = int.from_bytes(raw[i:i + 2], "little")
                events.append((0, scan, self.KEYEVENTF_UNICODE))
                events.append((0, scan, self.KEYEVENTF_UNICODE | self.KEYEVENTF_KEYUP))
        for i in range(0, len(events), 200):
            self._send(events[i:i + 200])

    # ---- 剪贴板 ----
    def _clip_hwnd(self) -> int:
        """剪贴板操作的 owner 窗口。

        踩过的坑：OpenClipboard(NULL) 之后 EmptyClipboard 会把 owner 置为 NULL，
        按文档这会让接下来的 SetClipboardData 直接失败。所以必须给一个真实 HWND。
        """
        try:
            hwnd = self._k32.GetConsoleWindow()      # 在 kernel32 里，不在 user32
            if not hwnd:
                hwnd = self._user32.GetDesktopWindow()
            return int(hwnd or 0)
        except Exception:
            return 0

    def _open(self, hwnd: Optional[int] = None) -> bool:
        owner = self._clip_hwnd() if hwnd is None else hwnd
        for _ in range(10):          # 实测 10 次 × 50ms 足够覆盖常见的占用者
            if self._user32.OpenClipboard(owner):
                return True
            time.sleep(0.05)
        return False

    def clipboard_set(self, text: str) -> bool:
        ctypes = self._ct
        if not self._open():
            return False
        try:
            self._user32.EmptyClipboard()
            data = text.encode("utf-16-le") + b"\x00\x00"
            handle = self._k32.GlobalAlloc(self.GMEM_MOVEABLE, len(data))
            if not handle:
                return False
            ptr = self._k32.GlobalLock(handle)
            if not ptr:
                self._k32.GlobalFree(handle)
                return False
            ctypes.memmove(ptr, data, len(data))
            self._k32.GlobalUnlock(handle)
            if not self._user32.SetClipboardData(self.CF_UNICODETEXT, handle):
                self._k32.GlobalFree(handle)
                return False
            return True
        finally:
            self._user32.CloseClipboard()

    def clipboard_get(self) -> str:
        ctypes = self._ct
        if not self._open():
            return ""
        try:
            handle = self._user32.GetClipboardData(self.CF_UNICODETEXT)
            if not handle:
                return ""
            ptr = self._k32.GlobalLock(handle)
            if not ptr:
                return ""
            try:
                return ctypes.wstring_at(ptr)
            finally:
                self._k32.GlobalUnlock(handle)
        finally:
            self._user32.CloseClipboard()

    def clipboard_snapshot(self) -> Dict[str, object]:
        """记录原始剪贴板：格式列表 + 文本内容。

        Windows 剪贴板里的图片/文件等格式无法用纯文本 API 还原，
        这里只保证文本能恢复，并如实报告是否存在无法恢复的格式。
        """
        snap: Dict[str, object] = {"ok": False, "text": None, "formats": [], "has_nontext": False}
        ctypes = self._ct
        if not self._open():
            return snap
        try:
            snap["ok"] = True
            fmt = 0
            ids: List[int] = []
            while len(ids) < 64:
                fmt = self._user32.EnumClipboardFormats(fmt)
                if not fmt:
                    break
                ids.append(int(fmt))
            snap["formats"] = ids
            snap["has_nontext"] = any(f not in (self.CF_TEXT, self.CF_UNICODETEXT) for f in ids)
            handle = self._user32.GetClipboardData(self.CF_UNICODETEXT)
            if handle:
                ptr = self._k32.GlobalLock(handle)
                if ptr:
                    try:
                        snap["text"] = ctypes.wstring_at(ptr)
                    finally:
                        self._k32.GlobalUnlock(handle)
        finally:
            self._user32.CloseClipboard()
        return snap

    def clipboard_restore(self, snap: Optional[Dict[str, object]]) -> bool:
        """把快照里的文本写回剪贴板。返回是否写过。"""
        if not snap or not snap.get("ok"):
            return False
        text = snap.get("text")
        if text is None:
            return False
        return self.clipboard_set(str(text))

    def clipboard_owner_is_us(self) -> bool:
        return bool(self._user32.GetClipboardOwner() == self._clip_hwnd())

    # ---- 应急停止 ----
    def failsafe(self) -> bool:
        pt = self._wt.POINT()
        if not self._user32.GetCursorPos(self._ct.byref(pt)):
            return False
        return pt.x == 0 and pt.y == 0


class PyAutoGuiBackend:
    """非 Windows 平台沿用 pyautogui + pyperclip（需 pip 安装）。"""

    def __init__(self) -> None:
        import pyautogui
        import pyperclip

        self._pag = pyautogui
        self._pc = pyperclip
        pyautogui.PAUSE = 0.02
        pyautogui.FAILSAFE = True

    def press(self, key: str) -> None:
        self._pag.press(key)

    def chord(self, keys: Sequence[str]) -> None:
        if not keys:
            return
        if len(keys) == 1:
            self._pag.press(keys[0])
        else:
            self._pag.hotkey(*keys)

    def release_modifiers(self) -> None:
        for key in ("ctrl", "shift", "alt", "command"):
            try:
                self._pag.keyUp(key)
            except Exception:
                pass

    def paste(self) -> None:
        self._pag.hotkey("command" if IS_MAC else "ctrl", "v")

    def type_text(self, text: str) -> None:
        self._pag.write(text, interval=0.01)

    def clipboard_set(self, text: str) -> bool:
        self._pc.copy(text)
        return True

    def clipboard_get(self) -> str:
        return self._pc.paste()

    def clipboard_snapshot(self) -> Dict[str, object]:
        try:
            return {"ok": True, "text": self._pc.paste(), "formats": [], "has_nontext": False}
        except Exception:
            return {"ok": False, "text": None, "formats": [], "has_nontext": False}

    def clipboard_restore(self, snap: Optional[Dict[str, object]]) -> bool:
        if not snap or not snap.get("ok") or snap.get("text") is None:
            return False
        self._pc.copy(str(snap["text"]))
        return True

    def clipboard_owner_is_us(self) -> bool:
        return False

    def failsafe(self) -> bool:
        return False


_backend = None


def get_backend():
    """懒加载输入后端：Windows 用 ctypes，其它平台用 pyautogui。"""
    global _backend
    if _backend is None:
        _backend = WinBackend() if IS_WIN else PyAutoGuiBackend()
    return _backend


# ============================ 前台窗口识别 ============================
def get_foreground_window() -> Tuple[str, int]:
    """返回 (标题, 进程 PID)。拿不到时返回 ("", 0)。"""
    if not IS_WIN:
        return "", 0
    try:
        import ctypes
        from ctypes import wintypes

        user32 = ctypes.WinDLL("user32", use_last_error=True)
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return "", 0
        buf = ctypes.create_unicode_buffer(512)
        user32.GetWindowTextW(hwnd, buf, 512)
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        return buf.value, int(pid.value)
    except Exception:
        return "", 0


def process_name(pid: int) -> str:
    """PID -> 可执行文件名（小写）。取不到返回空串。"""
    if not IS_WIN or not pid:
        return ""
    try:
        import ctypes
        from ctypes import wintypes

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
        handle = k32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
        if not handle:
            return ""
        try:
            buf = ctypes.create_unicode_buffer(1024)
            size = wintypes.DWORD(len(buf))
            if k32.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size)):
                return Path(buf.value).name.lower()
        finally:
            k32.CloseHandle(handle)
    except Exception:
        pass
    return ""


def window_class() -> str:
    """前台窗口的窗口类名。微信 4.x 的独立聊天窗是 mmui::ChatSingleWindow。"""
    if not IS_WIN:
        return ""
    try:
        import ctypes

        user32 = ctypes.WinDLL("user32", use_last_error=True)
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return ""
        buf = ctypes.create_unicode_buffer(256)
        n = user32.GetClassNameW(hwnd, buf, 256)
        return buf.value if n else ""
    except Exception:
        return ""


# 微信/QQ 的主窗口标题里不含会话名。在这种窗口上发消息等于盲发，
# 必须让用户把会话拉成独立聊天窗（微信双击会话行）后再发。
MAIN_WINDOW_TITLES = {
    "微信", "wechat", "weixin",
    "qq", "腾讯qq", "qqnt",
}


def is_main_window(title: str, cls: str = "") -> bool:
    """判断前台是不是"主窗口"这种不能盲发的窗口。"""
    low = (title or "").strip().lower()
    if low in MAIN_WINDOW_TITLES:
        return True
    if low.replace(" ", "") in MAIN_WINDOW_TITLES:
        return True
    # 微信主窗类名；不同版本会变，只作为辅助判据
    if cls and cls.lower() in ("wechatmainwindow", "mmui::mainwindow"):
        return True
    return False


PASTE_COMMIT_PER_CHAR = 0.012      # 秒/字；社区实测泵速约 17ms/字，这里取稍快的一档
PASTE_COMMIT_FLOOR = 0.06
PASTE_COMMIT_CEIL = 0.4


def paste_commit_delay(
    text: str, floor: float = PASTE_COMMIT_FLOOR, ceil: float = PASTE_COMMIT_CEIL
) -> float:
    """粘贴后等目标真正吃下这段文本的时间。

    社区实测的注入泵速约 17ms/字，Electron/Qt 的粘贴提交还是异步的。
    这里取 12ms/字（比实测稍快，真正的兜底是 --settle 的下限），
    并有上下限，避免长文本把节奏拖垮。
    """
    estimate = len(text or "") * PASTE_COMMIT_PER_CHAR
    return clamp(max(floor, estimate), floor, ceil)


# ---- 完整性级别（UIPI 预检） ----
_TOKEN_QUERY = 0x0008
_TOKEN_INTEGRITY_LEVEL = 25
_TOKEN_ELEVATION = 20


def _token_integrity(handle) -> Optional[int]:
    """从进程令牌里取出完整性级别 RID（0x1000 低 / 0x2000 中 / 0x3000 高）。"""
    try:
        import ctypes
        from ctypes import wintypes

        class SID_AND_ATTRIBUTES(ctypes.Structure):
            _fields_ = [("Sid", ctypes.c_void_p), ("Attributes", wintypes.DWORD)]

        class TOKEN_MANDATORY_LABEL(ctypes.Structure):
            _fields_ = [("Label", SID_AND_ATTRIBUTES)]

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        adv = ctypes.WinDLL("advapi32", use_last_error=True)
        adv.OpenProcessToken.argtypes = [wintypes.HANDLE, wintypes.DWORD,
                                         ctypes.POINTER(wintypes.HANDLE)]
        adv.OpenProcessToken.restype = wintypes.BOOL
        adv.GetTokenInformation.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p,
                                            wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
        adv.GetTokenInformation.restype = wintypes.BOOL
        adv.GetSidSubAuthorityCount.argtypes = [ctypes.c_void_p]
        adv.GetSidSubAuthorityCount.restype = ctypes.POINTER(ctypes.c_ubyte)
        adv.GetSidSubAuthority.argtypes = [ctypes.c_void_p, wintypes.DWORD]
        adv.GetSidSubAuthority.restype = ctypes.POINTER(wintypes.DWORD)

        tok = wintypes.HANDLE()
        if not adv.OpenProcessToken(handle, _TOKEN_QUERY, ctypes.byref(tok)):
            return None
        try:
            size = wintypes.DWORD(0)
            adv.GetTokenInformation(tok, _TOKEN_INTEGRITY_LEVEL, None, 0, ctypes.byref(size))
            if not size.value:
                return None
            buf = ctypes.create_string_buffer(size.value)
            if not adv.GetTokenInformation(
                tok, _TOKEN_INTEGRITY_LEVEL, ctypes.cast(buf, ctypes.c_void_p),
                size, ctypes.byref(size)
            ):
                return None
            label = ctypes.cast(buf, ctypes.POINTER(TOKEN_MANDATORY_LABEL)).contents
            sid = label.Label.Sid
            if not sid:
                return None
            count_ptr = adv.GetSidSubAuthorityCount(sid)
            if not count_ptr:
                return None
            count = count_ptr.contents.value
            if count < 1:
                return None
            sub = adv.GetSidSubAuthority(sid, count - 1)
            return int(sub.contents.value) if sub else None
        finally:
            k32.CloseHandle(tok)
    except Exception:
        return None


def integrity_level(pid: int) -> Optional[int]:
    """目标进程的完整性级别。拿不到返回 None。"""
    if not IS_WIN or not pid:
        return None
    try:
        import ctypes

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        handle = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not handle:
            return None
        try:
            return _token_integrity(handle)
        finally:
            k32.CloseHandle(handle)
    except Exception:
        return None


def self_integrity() -> Optional[int]:
    """当前进程的完整性级别。"""
    if not IS_WIN:
        return None
    try:
        import ctypes

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        return _token_integrity(k32.GetCurrentProcess())
    except Exception:
        return None


# --target 的进程白名单。自绘客户端不暴露 UIA 输入框，只能靠进程名约束前台窗口。
TARGET_ALIASES = {
    "wechat": {"weixin.exe", "wechat.exe"},
    "微信": {"weixin.exe", "wechat.exe"},
    "weixin": {"weixin.exe", "wechat.exe"},
    "qq": {"qq.exe", "qqnt.exe", "qqsclauncher.exe"},
    "qqnt": {"qq.exe", "qqnt.exe", "qqsclauncher.exe"},
}


def target_processes(spec: str) -> set:
    """'wechat' / 'qq' / 'wechat,qq' / 'a.exe,b.exe' -> 进程名集合（小写）。

    逗号分隔时要逐个 token 展开别名：早期实现只要出现逗号就整体当成"自定义进程名"，
    于是 'wechat,qq' 会变成 {'wechat','qq'}，永远匹配不上真实进程名。
    空集合表示不约束。
    """
    if not spec:
        return set()
    out: set = set()
    for raw in spec.split(","):
        token = raw.strip().lower()
        if not token:
            continue
        if token in TARGET_ALIASES:
            out |= set(TARGET_ALIASES[token])
        else:
            out.add(token)
    return out


def foreground_matches(processes: set) -> bool:
    """前台窗口是否属于指定进程集合。集合为空时永远返回 True。"""
    if not processes:
        return True
    _title, pid = get_foreground_window()
    name = process_name(pid)
    return bool(name) and name in processes


# ---- 窗口标题校验 ----
# 微信/QQ 的窗口标题就是当前会话名（例如 "张三" 或 "张三 - 微信"）。
# 只校验进程挡不住"在微信内部切错聊天窗口"，标题校验补上这一段。
def split_patterns(spec: str) -> List[str]:
    return [p.strip() for p in (spec or "").split(",") if p.strip()]


def title_matches(title: str, patterns: Sequence[str]) -> bool:
    """任一模式命中即算匹配。're:' 前缀走正则，其余按不区分大小写的子串。"""
    if not patterns:
        return True
    low = (title or "").lower()
    for pat in patterns:
        if not pat:
            continue
        if pat.lower().startswith("re:"):
            expr = pat[3:]
            try:
                if re.search(expr, title or "", re.IGNORECASE):
                    return True
            except re.error:
                log.warning("正则无效，忽略该模式：%r", pat)
                continue
        elif pat.lower() in low:
            return True
    return False


def title_excluded(title: str, patterns: Sequence[str]) -> bool:
    """命中任一排除模式即视为不安全窗口。"""
    if not patterns:
        return False
    low = (title or "").lower()
    for pat in patterns:
        if not pat:
            continue
        if pat.lower().startswith("re:"):
            try:
                if re.search(pat[3:], title or "", re.IGNORECASE):
                    return True
            except re.error:
                continue
        elif pat.lower() in low:
            return True
    return False


# ============================ 单实例锁 ============================
class SingleInstance:
    """命名互斥体：防止两个实例同时抢键盘，把内容打进错误的窗口。"""

    ERROR_ALREADY_EXISTS = 183

    def __init__(self, name: str = "bomb_sender_v23") -> None:
        self.handle = None
        self.acquired = True
        if not IS_WIN:
            return
        try:
            import ctypes
            from ctypes import wintypes

            k32 = ctypes.WinDLL("kernel32", use_last_error=True)
            k32.CreateMutexW.argtypes = [ctypes.c_void_p, wintypes.BOOL, wintypes.LPCWSTR]
            k32.CreateMutexW.restype = wintypes.HANDLE
            k32.CloseHandle.argtypes = [wintypes.HANDLE]
            self._k32 = k32
            self.handle = k32.CreateMutexW(None, False, f"Local\\{name}")
            if not self.handle:
                return
            self.acquired = ctypes.get_last_error() != self.ERROR_ALREADY_EXISTS
        except Exception:
            self.acquired = True

    def release(self) -> None:
        if self.handle:
            try:
                self._k32.CloseHandle(self.handle)
            except Exception:
                pass
            self.handle = None
# ============================ 配置 ============================
@dataclass
class Config:
    # --- 内容与条数 ---
    content: str = ""
    count: int = 10
    split_lines: bool = False          # 按行拆成多条轮流发
    pool: str = ""                     # 词库文件（逗号分隔），供 {pool} 使用
    weights: str = ""                  # 多段内容权重，如 "3,1,1"
    vary: str = "none"                 # none / space / zwj / both
    seed: int = 0                      # 0 = 每次随机；非 0 固定随机序列，便于复现

    # --- 节奏 ---
    delay: float = 3.0                 # 默认间隔；公开资料里 <2.5 秒无任何支撑
    settle: float = 0.3                # 粘贴后、回车前的等待
    jitter: float = 1.0                # 间隔随机抖动幅度（秒，双向）
    countdown: float = 5.0             # 开始前倒计时
    press_key: str = "enter"           # 支持组合键：ctrl+enter / alt+s …

    # --- 安全护栏 ---
    target: str = ""                   # 目标进程白名单（wechat / qq / 自定义进程名）
    target_wait: float = 15.0          # 等待切到目标进程的秒数
    title_contains: str = ""           # 前台窗口标题必须命中的模式（逗号分隔）
    title_exclude: str = ""            # 命中即视为危险窗口
    lock_window: bool = False          # 前台窗口所属进程变化即中止
    strict_window: bool = False        # 前台是客户端主窗口时直接拒发（而非只提醒）
    verify_first: bool = False         # 第一条后暂停确认
    restore_clipboard: bool = True     # 结束后恢复原剪贴板
    clear_input: bool = True           # 粘贴前先 Ctrl+A + Delete 清空输入框
    max_per_hour: int = 60             # 滚动 1 小时总条数上限，0 = 不限
    max_per_day: int = 200             # 滚动 24 小时总条数上限，0 = 不限
    max_per_chat_hour: int = 30        # 同一会话滚动 1 小时上限，0 = 不限
    backoff_on_fail: float = 30.0      # 某条异常后的退避秒数，0 = 不退避
    window: str = ""                   # 允许发送的时段，如 09:00-18:00
    outside_window: str = "skip"       # skip / wait / send

    # --- 运行方式 ---
    dry_run: bool = False
    skip_confirm: bool = False
    hotkey: str = "f12"
    save_config: bool = True
    allow_multi: bool = False          # 允许同时跑多个实例
    preview: int = 0                   # >0 时打印前 N 条渲染结果

    # --- 批量 ---
    batch: str = ""                    # 联系人列表文件
    per_contact: int = 0               # 每个联系人发几条，0 = 用 count
    batch_gap: float = 8.0             # 两个联系人之间的等待
    resume: bool = False               # 从 state 文件续跑
    state: str = ""                    # state 文件路径
    search_hotkey: str = "ctrl+f"
    search_wait: float = 0.9
    open_wait: float = 0.8
    skip_title_check: bool = False     # 批量时不校验窗口标题（危险）


# 这些字段只对本次运行有意义，不写回配置文件
_TRANSIENT_FIELDS = (
    "dry_run", "skip_confirm", "preview", "batch", "resume", "state",
    "allow_multi", "save_config",
)


def _coerce_like(old, value):
    """按字段当前类型转换配置值。

    原来的 type(old)(value) 有个真 bug：配置里写 "false" 会被 bool("false") 变成 True。
    """
    if isinstance(old, bool):
        if isinstance(value, str):
            return value.strip().lower() in ("1", "true", "yes", "y", "on", "是")
        return bool(value)
    if isinstance(old, int):
        return int(float(value))
    if isinstance(old, float):
        return float(value)
    if isinstance(old, str):
        return str(value)
    return value


def load_config() -> Config:
    cfg = Config()
    if not CONFIG_PATH.exists():
        return cfg
    try:
        data = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    except Exception as exc:
        print(f"  ! 配置文件读取失败，忽略：{exc}")
        return cfg
    for key, value in data.items():
        if hasattr(cfg, key):
            try:
                setattr(cfg, key, _coerce_like(getattr(cfg, key), value))
            except Exception:
                pass
    return cfg


def save_config(cfg: Config) -> None:
    data = asdict(cfg)
    for key in _TRANSIENT_FIELDS:
        data.pop(key, None)
    try:
        CONFIG_PATH.write_text(
            json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        log.info("配置已保存到 %s", CONFIG_PATH)
    except Exception as exc:
        log.warning("配置保存失败：%s", exc)


# ============================ 内容模板 ============================
# 支持：{n} {n:03d} {total} {time} {date} {datetime} {ts} {uuid}
#       {rand:a|b|c} {randint:1-100} {pool} {pool1} {pool2} …
# 转义：{{ -> {   }} -> }
TOKEN_RE = re.compile(r"\{\{|\}\}|\{([A-Za-z_][A-Za-z0-9_]*)(?::([^{}]*))?\}")
VARY_MODES = ("none", "space", "zwj", "both")
_RANGE_RE = re.compile(r"^\s*(-?\d+)\s*[-~,]\s*(-?\d+)\s*$")


@dataclass
class RenderContext:
    index: int = 1
    total: int = 1
    pools: List[List[str]] = field(default_factory=list)
    rng: random.Random = field(default_factory=random.Random)
    now: datetime = field(default_factory=datetime.now)
    chat_name: str = ""
    _warned: set = field(default_factory=set)


def _fmt_int(value: int, spec: str) -> str:
    spec = (spec or "").strip()
    if not spec:
        return str(value)
    if spec.isdigit():                      # {n:3} -> 至少 3 位，前面补 0
        return str(value).zfill(int(spec))
    try:
        return format(value, spec)          # {n:03d} / {n:x}
    except Exception:
        return str(value)


def _choose_pool(ctx: RenderContext, name: str) -> Optional[str]:
    if not ctx.pools:
        return None
    if name in ("pool", "pool1"):
        idx = 0
    else:
        digits = name[len("pool"):]
        if not digits.isdigit():
            return None
        idx = int(digits) - 1
    if idx < 0 or idx >= len(ctx.pools) or not ctx.pools[idx]:
        return None
    return ctx.rng.choice(ctx.pools[idx])


def render_template(text: str, ctx: RenderContext) -> str:
    """把模板里的占位符换成实际内容。认不出的占位符原样保留。"""

    def replace(match: "re.Match[str]") -> str:
        token = match.group(0)
        if token == "{{":
            return "{"
        if token == "}}":
            return "}"
        name = (match.group(1) or "").lower()
        arg = match.group(2) or ""

        if name in ("n", "index", "seq", "i"):
            return _fmt_int(ctx.index, arg)
        if name in ("total", "count"):
            return _fmt_int(ctx.total, arg)
        if name == "time":
            return ctx.now.strftime(arg or "%H:%M:%S")
        if name == "date":
            return ctx.now.strftime(arg or "%Y-%m-%d")
        if name == "datetime":
            return ctx.now.strftime(arg or "%Y-%m-%d %H:%M:%S")
        if name in ("ts", "timestamp"):
            return str(int(ctx.now.timestamp()))
        if name in ("uuid", "rand_id"):
            # 走 ctx.rng 而不是 uuid4()：否则 --seed 固定了也复现不出同一份内容
            return "%08x" % ctx.rng.getrandbits(32)
        if name == "chat":
            # 没给会话名时保留字面量，别把用户的文本悄悄吃掉
            return ctx.chat_name or token
        if name in ("rand", "random", "choice"):
            if not arg:
                return token
            options = arg.split("|")
            return ctx.rng.choice(options)
        if name in ("randint", "random_int"):
            m = _RANGE_RE.match(arg)
            if not m:
                return token
            lo, hi = int(m.group(1)), int(m.group(2))
            if lo > hi:
                lo, hi = hi, lo
            return str(ctx.rng.randint(lo, hi))
        if name.startswith("pool"):
            picked = _choose_pool(ctx, name)
            return token if picked is None else picked
        if name not in ctx._warned:
            ctx._warned.add(name)
            log.warning("未知占位符 {%s}，原样保留", name)
        return token

    return TOKEN_RE.sub(replace, text or "")


def apply_vary(text: str, mode: str, rng: random.Random, index: int) -> str:
    """对重复内容做极轻微变异。

    第 1 条永远原样保留，方便人工核对到底发的是什么。
    这些变异很轻，只用来打破"逐字节相同"，不是绕过检测的承诺。
    """
    mode = (mode or "none").lower()
    if mode == "none" or index <= 1 or not text:
        return text
    if mode in ("space", "both"):
        text = text + " " * rng.randint(1, 2)
    if mode in ("zwj", "both"):
        pos = rng.randint(0, max(0, len(text) - 1))
        text = text[:pos] + "\u200b" + text[pos:]
    return text


def load_pools(spec: str) -> List[List[str]]:
    """'a.txt,b.txt' -> [a 的非空行, b 的非空行]。文件缺失直接报错。"""
    pools: List[List[str]] = []
    for raw in (spec or "").split(","):
        path_str = raw.strip()
        if not path_str:
            continue
        path = Path(path_str)
        if not path.is_absolute():
            path = BASE_DIR / path
        if not path.exists():
            raise FileNotFoundError(f"词库文件不存在：{path}")
        lines = [ln.strip() for ln in path.read_text(encoding="utf-8").splitlines()]
        pools.append([ln for ln in lines if ln])
    return pools


def split_blocks(content: str, split_lines: bool) -> List[str]:
    """把配置内容切成多段。

    split_lines：每个非空行是一段；
    否则若含独占一行的 ---，按它分段；再否则整体一段。
    """
    content = (content or "").replace("\r\n", "\n").replace("\r", "\n")
    if split_lines:
        return [ln for ln in content.splitlines() if ln.strip()]
    parts = re.split(r"(?m)^[ \t]*---[ \t]*$", content)
    blocks = [p.strip("\n") for p in parts if p.strip()]
    return blocks or [content]


def expand_weights(blocks: List[str], weights: str) -> List[str]:
    """'3,1,1' -> [b0,b0,b0,b1,b2]。权重数量对不上时忽略权重。"""
    raw = [w.strip() for w in (weights or "").split(",") if w.strip()]
    if not raw or len(raw) != len(blocks):
        return list(blocks)
    out: List[str] = []
    for block, w in zip(blocks, raw):
        try:
            n = max(0, int(float(w)))
        except ValueError:
            return list(blocks)
        out.extend([block] * n)
    # 全是 0 时返回空列表，让上层报"没有有效内容"，而不是偷偷按 1:1 发
    return out


def parse_window(spec: str) -> Optional[Tuple[int, int]]:
    """'09:00-18:00' -> (540, 1080)（分钟）。支持跨零点 22:00-06:00。"""
    m = re.fullmatch(r"\s*(\d{1,2}):(\d{2})\s*-\s*(\d{1,2}):(\d{2})\s*", spec or "")
    if not m:
        return None
    h1, m1, h2, m2 = (int(g) for g in m.groups())
    if not (0 <= h1 < 24 and 0 <= h2 < 24 and 0 <= m1 < 60 and 0 <= m2 < 60):
        return None
    return h1 * 60 + m1, h2 * 60 + m2


def in_window(now: datetime, span: Optional[Tuple[int, int]]) -> bool:
    if span is None:
        return True
    start, end = span
    minute = now.hour * 60 + now.minute
    if start == end:
        return True
    if start < end:
        return start <= minute < end
    return minute >= start or minute < end      # 跨零点


def expected_interval(delay: float, jitter: float) -> float:
    """delay ± jitter 均匀分布下 max(间隔, 0) 的期望值，用于更准的 ETA。"""
    delay = max(0.0, float(delay))
    jitter = max(0.0, float(jitter))
    if jitter <= 0 or jitter <= delay:
        return delay
    return (jitter + delay) ** 2 / (4 * jitter)


# ============================ 速率护栏 ============================
class RateGovernor:
    """滚动窗口限速：总量/小时、总量/天、单会话/小时。

    这些上限来自公开风控资料里最保守的一档（详见 docs/风控调研.md），
    目的是在平台动手之前先自己停下来。
    """

    def __init__(self, per_hour: int, per_day: int, per_chat_hour: int) -> None:
        self.per_hour = max(0, per_hour)
        self.per_day = max(0, per_day)
        self.per_chat_hour = max(0, per_chat_hour)
        self._all: deque = deque()
        self._chats: Dict[str, deque] = {}

    @staticmethod
    def _trim(bucket: deque, span: float, now: float) -> None:
        while bucket and now - bucket[0] > span:
            bucket.popleft()

    def check(self, chat_key: str = "") -> Optional[str]:
        """返回 None 表示可以发；否则返回人话原因。"""
        now = time.monotonic()
        self._trim(self._all, 86400.0, now)
        day = len(self._all)
        if self.per_day and day >= self.per_day:
            return f"已达滚动 24 小时上限 {self.per_day} 条"
        hour = sum(1 for t in self._all if now - t <= 3600.0)
        if self.per_hour and hour >= self.per_hour:
            return f"已达滚动 1 小时上限 {self.per_hour} 条"
        if chat_key and self.per_chat_hour:
            bucket = self._chats.setdefault(chat_key, deque())
            self._trim(bucket, 3600.0, now)
            if len(bucket) >= self.per_chat_hour:
                return f"会话「{chat_key}」已达滚动 1 小时上限 {self.per_chat_hour} 条"
        return None

    def record(self, chat_key: str = "") -> None:
        now = time.monotonic()
        self._all.append(now)
        if chat_key:
            self._chats.setdefault(chat_key, deque()).append(now)

    def stats(self) -> str:
        now = time.monotonic()
        self._trim(self._all, 86400.0, now)
        hour = sum(1 for t in self._all if now - t <= 3600.0)
        return f"本机滚动计数：1 小时 {hour} 条 / 24 小时 {len(self._all)} 条"


# ============================ 发送核心 ============================
class Sender:
    def __init__(
        self,
        cfg: Config,
        messages: List[str],
        watcher: AbortWatcher,
        chat_key: str = "",
        governor: Optional[RateGovernor] = None,
        progress_cb: Optional[Callable[[int, int, str], None]] = None,
        quiet: bool = False,
    ) -> None:
        self.cfg = cfg
        self.messages = messages
        self.watcher = watcher
        self.chat_key = chat_key
        self.governor = governor
        self.progress_cb = progress_cb
        self.quiet = quiet
        self.sleeper = Sleeper(watcher)
        self.sent = 0
        self.failed = 0
        self.started_at: float = 0.0
        self._intervals: deque = deque(maxlen=20)
        self._last_tick: Optional[float] = None
        self._window_pid: int = 0
        self._window_title: str = ""
        self._targets: set = target_processes(cfg.target)
        self._title_need: List[str] = split_patterns(cfg.title_contains)
        self._title_deny: List[str] = split_patterns(cfg.title_exclude)
        self._chord: List[str] = parse_chord(cfg.press_key)
        self._clip_snapshot: Optional[Dict[str, object]] = None
        self._main_window_warned = False
        self.backend = get_backend()

    def _say(self, text: str) -> None:
        if not self.quiet:
            print(text)

    # ---------- 内容写入 ----------
    def _set_clipboard(self, text: str) -> bool:
        for attempt in range(3):
            try:
                if self.backend.clipboard_set(text) and self.backend.clipboard_get() == text:
                    return True
            except Exception as exc:
                log.debug("剪贴板写入失败(第%d次): %s", attempt + 1, exc)
            time.sleep(0.12)
        return False

    def _type_text(self, text: str) -> None:
        """剪贴板不可用时的兜底输入。"""
        if not IS_WIN and not text.isascii():
            raise RuntimeError("剪贴板不可用，且当前平台无法直接注入非 ASCII 字符")
        self.backend.type_text(text)

    def _write_content(self, text: str) -> None:
        if self._set_clipboard(text):
            self.backend.paste()
        else:
            log.warning("剪贴板不可用，回退到直接键入")
            self._type_text(text)

    def _clear_input(self) -> None:
        """粘贴前清空输入框。

        不清的话，上一轮只粘了一半、或者用户自己打的草稿，会被拼在新内容前面一起发出去。
        连做两遍是防第一次被输入法/焦点切换吃掉。
        """
        ctrl_a = parse_chord("ctrl+a")
        try:
            for _ in range(2):
                self.backend.chord(ctrl_a)
                time.sleep(0.03)
                self.backend.press("delete")
                time.sleep(0.03)
        except Exception as exc:
            log.debug("清空输入框失败：%s", exc)
        finally:
            try:
                self.backend.release_modifiers()
            except Exception:
                pass

    # ---------- 窗口校验 ----------
    def _check_windows(self) -> None:
        """发送前确认前台窗口还是我们要的那个。任何一项不过就抛异常中止。"""
        title, pid = get_foreground_window()
        cls = window_class()

        if self.cfg.lock_window and self._window_pid and pid and pid != self._window_pid:
            raise RuntimeError(
                f"前台窗口已切换：pid {pid}（{title!r}）!= 锁定 pid {self._window_pid}"
            )

        if self._targets:
            name = process_name(pid)
            if not (name and name in self._targets):
                raise RuntimeError(
                    f"前台不是目标进程：{name or '?'}（{title!r}），要求 {sorted(self._targets)}"
                )

        if self._title_deny and title_excluded(title, self._title_deny):
            raise RuntimeError(f"前台窗口命中排除规则：{title!r}")

        if self._title_need and not title_matches(title, self._title_need):
            raise RuntimeError(
                f"前台窗口标题不匹配：{title!r}，要求包含 {self._title_need}"
            )

        # 主窗口标题里没有会话名，在这种窗口上发等于盲发
        if is_main_window(title, cls) and not self._title_need:
            msg = (
                f"前台是客户端主窗口（{title!r}，类 {cls or '?'}），标题里没有会话名，"
                "无法确认发给了谁。微信请双击会话把聊天拉成独立窗口，"
                "或用 --title-contains 指定会话名。"
            )
            if self.cfg.strict_window:
                raise RuntimeError(msg)
            if not self._main_window_warned:
                self._main_window_warned = True
                self._say("  ! " + msg)

    # ---------- 单条发送 ----------
    def send_one(self, text: str) -> bool:
        """发送一条。返回 False 表示等待期间被中止，未按下发送键。"""
        self._check_windows()

        if self.governor:
            block = self.governor.check(self.chat_key)
            if block:
                raise RuntimeError(f"速率护栏：{block}")

        if self.cfg.clear_input:
            self._clear_input()
        self._write_content(text)

        # 粘贴是异步提交的：内容越长越要等，否则会"粘了半截就回车"        wait = max(self.cfg.settle, paste_commit_delay(text))
        if wait > 0:
            if not self.sleeper.sleep(wait):
                return False
        # 剪贴板粘贴后可能还在提交，回车前再确认一次窗口没变
        self._check_windows()
        try:
            self.backend.chord(self._chord)
        finally:
            # 中途异常也要松开修饰键，避免 Ctrl 卡住污染用户后续输入
            try:
                self.backend.release_modifiers()
            except Exception:
                pass
        if self.governor:
            self.governor.record(self.chat_key)
        return True

    # ---------- 节奏 ----------
    def _next_delay(self) -> float:
        delay = self.cfg.delay
        if self.cfg.jitter > 0:
            delay += random.uniform(-self.cfg.jitter, self.cfg.jitter)
        return max(delay, 0.0)

    # ---------- 进度 ----------
    def _render_progress(self, done: int, total: int) -> None:
        elapsed = time.monotonic() - self.started_at
        rate = done / elapsed if elapsed > 0 else 0.0
        remain = (total - done) / rate if rate > 0 else 0.0
        if self._intervals:  # 用最近若干条的真实间隔估 ETA，比总体平均更贴近当前节奏
            mean_interval = sum(self._intervals) / len(self._intervals)
            if mean_interval > 0:
                remain = (total - done) * mean_interval
                rate = 1.0 / mean_interval
        pct = done / total * 100 if total else 100.0
        if self.progress_cb:
            try:
                self.progress_cb(done, total, fmt_duration(remain))
            except Exception:
                pass
            return
        bar_len = 18
        filled = int(bar_len * pct / 100)
        bar = "█" * filled + "·" * (bar_len - filled)
        line = (
            f"\r[{bar}] {done}/{total} {pct:5.1f}% "
            f"| 已用 {fmt_duration(elapsed)} | ETA {fmt_duration(remain)} "
            f"| 失败 {self.failed}"
        )
        sys.stdout.write(line.ljust(96))
        sys.stdout.flush()

    # ---------- 目标确认 ----------
    def _await_target(self) -> bool:
        """等到前台窗口满足进程/标题条件；超时或被中止返回 False。"""
        what = f"{sorted(self._targets)}" if self._targets else "任意窗口"
        if self._title_need:
            what += f" + 标题含 {self._title_need}"
        self._say(
            f"  等待前台切到目标 {what}，最多 {self.cfg.target_wait:.0f} 秒…"
        )
        deadline = time.monotonic() + self.cfg.target_wait
        while time.monotonic() < deadline:
            if self.watcher.poll():
                if not self.quiet:
                    print()
                return False
            try:
                self._check_windows()
                self._say("\r  已确认目标窗口 ✓" + " " * 40)
                return True
            except RuntimeError:
                time.sleep(0.2)
        if not self.quiet:
            print()
        return False

    # ---------- 剪贴板快照 ----------
    def _check_uipi(self) -> None:
        """目标窗口权限更高时 SendInput 会被系统静默丢弃，这里提前说清楚。

        SendInput 被 UIPI 挡下时不报错、返回值也正常，只会"什么都没发生"，
        所以唯一靠谱的做法是在发之前比对完整性级别。
        """
        if not IS_WIN:
            return
        try:
            _title, pid = get_foreground_window()
        except Exception:
            return
        target = integrity_level(pid)
        mine = self_integrity()
        if target is None or mine is None or target <= mine:
            return
        self._say("  ! 目标窗口以更高权限运行（完整性级别更高）。SendInput 会被系统静默丢弃，"
                  "表面报成功但一个字都发不出去。请以管理员身份运行本工具。")

    def snapshot_clipboard(self) -> None:
        if not self.cfg.restore_clipboard:
            return
        try:
            self._clip_snapshot = self.backend.clipboard_snapshot()
            if self._clip_snapshot and self._clip_snapshot.get("has_nontext"):
                self._say("  · 剪贴板里有图片/文件等非文本内容，结束后只能恢复其中的文本。")
        except Exception as exc:
            log.debug("剪贴板快照失败：%s", exc)

    def restore_clipboard(self) -> None:
        if not self.cfg.restore_clipboard or not self._clip_snapshot:
            return
        try:
            if self.backend.clipboard_restore(self._clip_snapshot):
                log.info("已恢复原剪贴板内容")
        except Exception as exc:
            log.debug("剪贴板恢复失败：%s", exc)

    # ---------- 主循环 ----------
    def run(self, await_target: bool = True, countdown: Optional[float] = None) -> None:
        total = len(self.messages)
        self.started_at = time.monotonic()
        self._last_tick = self.started_at
        self.snapshot_clipboard()
        self._check_uipi()

        if self.cfg.lock_window:
            self._window_title, self._window_pid = get_foreground_window()
            if self._window_pid:
                log.info("锁定前台窗口：pid=%d %s", self._window_pid, self._window_title)

        if await_target and (self._targets or self._title_need):
            if not self._await_target():
                reason = self.watcher.reason or f"等待 {self.cfg.target_wait:.0f}s 内未切到目标窗口"
                self.watcher.stop(reason)
                self._finish()
                return

        wait = self.cfg.countdown if countdown is None else countdown
        if wait and wait > 0:
            self._say(f"  {wait:.0f} 秒后开始，请切到目标窗口…")
            if not self.sleeper.sleep(wait):
                self._finish()
                return

        if not self.quiet:
            print()
        try:
            for index in range(total):
                if self.watcher.poll():
                    break
                text = self.messages[index]
                if self.backend.failsafe():
                    self.watcher.stop("鼠标移至屏幕左上角（FailSafe）")
                    break
                try:
                    completed = self.send_one(text)
                except FailSafe:
                    self.watcher.stop("鼠标移至屏幕左上角（FailSafe）")
                    break
                except Exception as exc:
                    self.failed += 1
                    msg = str(exc)
                    log.error("第 %d 条发送异常：%s", index + 1, msg)
                    # 窗口/护栏类问题继续发只会扩大伤害，直接停
                    if any(k in msg for k in ("前台窗口已切换", "前台不是目标进程",
                                              "前台窗口标题不匹配", "命中排除规则",
                                              "速率护栏")):
                        self.watcher.stop(msg)
                        break
                    if self.cfg.backoff_on_fail > 0:
                        self._say(f"  ! 退避 {self.cfg.backoff_on_fail:.0f}s 后继续…")
                        if not self.sleeper.sleep(self.cfg.backoff_on_fail):
                            break
                else:
                    if not completed:  # 等待期间被中止，这条没有按下发送键
                        break
                    self.sent += 1

                now = time.monotonic()
                if self._last_tick is not None:
                    self._intervals.append(now - self._last_tick)
                self._last_tick = now
                self._render_progress(self.sent + self.failed, total)

                if self.cfg.verify_first and index == 0 and self.sent == 1:
                    self._pause_for_verification()

                if index < total - 1:
                    if not self.sleeper.sleep(self._next_delay()):
                        break
        except KeyboardInterrupt:
            self.watcher.stop("用户按下 Ctrl+C")
        finally:
            self._finish()

    def _finish(self) -> None:
        if not self.quiet:
            print()
        self.summary()
        self.restore_clipboard()

    def _pause_for_verification(self) -> None:
        self._say("\n  · 已发送第 1 条，检查目标窗口是否收到。")
        if ask("  继续发送？(Y/n)", "y").lower() in ("n", "no", "否"):
            self.watcher.stop("首条校验后人工停止")

    def summary(self) -> None:
        elapsed = time.monotonic() - self.started_at if self.started_at else 0.0
        planned = len(self.messages)
        done = self.sent + self.failed
        self._say("\n【执行结果】")
        self._say(f"  计划发送：{planned} 条")
        self._say(f"  成功发送：{self.sent} 条")
        if self.failed:
            self._say(f"  失败条数：{self.failed} 条")
        self._say(f"  实际耗时：{elapsed:.1f}s（{fmt_duration(elapsed)}）")
        if elapsed > 0 and self.sent:
            self._say(f"  平均速度：{self.sent / elapsed:.2f} 条/秒")
        if done < planned:
            reason = self.watcher.reason or "未知原因"
            self._say(f"  提前结束：剩余 {planned - done} 条未发送（{reason}）")
        if self.governor:
            self._say("  " + self.governor.stats())
        log.info(
            "完成 计划=%d 成功=%d 失败=%d 耗时=%.1fs 结束原因=%s",
            planned,
            self.sent,
            self.failed,
            elapsed,
            self.watcher.reason or "正常完成",
        )


# ============================ 批量多目标 ============================
def load_contacts(path_str: str) -> List[str]:
    """每行一个联系人；以 # 开头的行是注释。也接受 CSV（取第一列）。

    第一列走 csv 解析而不是 split(',')：引号里的逗号属于字段内容
    （'"张,三",备注' 的名字是 '张,三'，不是 '张'）。
    """
    path = Path(path_str)
    if not path.is_absolute():
        path = BASE_DIR / path
    if not path.exists():
        raise FileNotFoundError(f"联系人列表不存在：{path}")
    text = path.read_text(encoding="utf-8-sig")
    names: List[str] = []
    seen = set()
    for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        try:
            row = next(csv.reader([line]))
        except Exception:
            row = [line]
        name = (row[0] if row else "").strip()
        if name and name not in seen:
            seen.add(name)
            names.append(name)
    return names


class BatchSender:
    """逐个联系人：搜索 → 打开会话 → 校验标题 → 发送 → 下一个。"""

    def __init__(self, cfg: Config, watcher: AbortWatcher, governor: RateGovernor) -> None:
        self.cfg = cfg
        self.watcher = watcher
        self.governor = governor
        self.sleeper = Sleeper(watcher)
        self.backend = get_backend()
        self.names: List[str] = []
        self.done: Dict[str, int] = {}
        self.failed: Dict[str, str] = {}
        self.state_path = self._state_path()
        self.per_contact = cfg.per_contact if cfg.per_contact > 0 else cfg.count
        self.pools = load_pools(cfg.pool)

    def _state_path(self) -> Path:
        if self.cfg.state:
            p = Path(self.cfg.state)
            return p if p.is_absolute() else BASE_DIR / p
        stem = Path(self.cfg.batch).stem or "batch"
        return BASE_DIR / f"batch_state_{stem}.json"

    # ---------- 状态 ----------
    def load_state(self) -> None:
        if not self.cfg.resume or not self.state_path.exists():
            return
        try:
            data = json.loads(self.state_path.read_text(encoding="utf-8"))
            self.done = {k: int(v) for k, v in (data.get("done") or {}).items()}
            self.failed = dict(data.get("failed") or {})
            print(f"  续跑：已完成 {len(self.done)} 人，失败 {len(self.failed)} 人")
        except Exception as exc:
            print(f"  ! state 读取失败，忽略：{exc}")

    def save_state(self) -> None:
        payload = {
            "version": 1,
            "batch": str(self.cfg.batch),
            "updated": datetime.now().isoformat(timespec="seconds"),
            "done": self.done,
            "failed": self.failed,
        }
        try:
            self.state_path.write_text(
                json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        except Exception as exc:
            print(f"  ! state 写入失败：{exc}")

    # ---------- 打开会话 ----------
    def _clear_search(self) -> None:
        self.backend.chord(parse_chord(self.cfg.search_hotkey))
        time.sleep(0.25)
        self.backend.chord(parse_chord("ctrl+a"))
        time.sleep(0.05)
        self.backend.press("delete")
        time.sleep(0.05)

    def _current_title(self) -> str:
        return get_foreground_window()[0]

    def open_contact(self, name: str) -> Tuple[bool, str]:
        """搜索并打开会话。返回 (是否可信, 原因)。"""
        self._clear_search()
        if self.backend.clipboard_set(name):
            self.backend.paste()
        else:
            self.backend.type_text(name)
        if not self.sleeper.sleep(self.cfg.search_wait):
            return False, "等待搜索结果时被中止"
        self.backend.press("enter")
        if not self.sleeper.sleep(self.cfg.open_wait):
            return False, "等待会话打开时被中止"

        if self.cfg.skip_title_check:
            return True, "跳过标题校验"

        title = self._current_title()
        if title_matches(title, [name]):
            return True, title
        # 可能还停在搜索面板：按 Esc 收起后再看一次
        self.backend.press("esc")
        time.sleep(0.25)
        title2 = self._current_title()
        if title_matches(title2, [name]):
            return True, title2
        return False, f"窗口标题 {title2!r} 与「{name}」不符"

    # ---------- 主流程 ----------
    def run(self) -> None:
        self.names = load_contacts(self.cfg.batch)
        if not self.names:
            print("联系人列表是空的。")
            return
        self.load_state()

        pending = [n for n in self.names if n not in self.done]
        print(f"\n【批量计划】共 {len(self.names)} 人，待发 {len(pending)} 人，"
              f"每人 {self.per_contact} 条，目标进程 {self.cfg.target or '不限'}")
        print(f"  联系人之间间隔 {self.cfg.batch_gap:.0f}s，状态文件 {self.state_path}")
        if self.pools:
            print(f"  词库：{len(self.pools)} 组")

        for idx, name in enumerate(self.names, start=1):
            if self.watcher.poll():
                break
            if name in self.done:
                print(f"\n[{idx}/{len(self.names)}] 跳过（已完成）{name}")
                continue
            block = self.governor.check(name)
            if block:
                print(f"\n[{idx}/{len(self.names)}] 停止：{block}")
                self.watcher.stop(block)
                break

            print(f"\n[{idx}/{len(self.names)}] → {name}")
            try:
                ok, info = self.open_contact(name)
            except Exception as exc:
                ok, info = False, f"打开会话异常：{exc}"
            if not ok:
                print(f"  ✗ {info}，跳过这个人")
                self.failed[name] = info
                log.warning("批量：%s 打开失败 - %s", name, info)
                self.save_state()
                continue
            print(f"  ✓ 已打开：{info}")
            log.info("批量：%s 已打开（标题 %s）", name, info)

            messages = build_messages(
                self.cfg, count=self.per_contact, pools=self.pools,
                seed=self.cfg.seed or None, chat_name=name,
            )
            if self.watcher.poll():
                break
            sender = Sender(
                self.cfg, messages, self.watcher,
                chat_key=name, governor=self.governor,
            )
            sender.run(await_target=False, countdown=self.cfg.countdown)
            if sender.sent:
                self.done[name] = sender.sent
                self.failed.pop(name, None)
            else:
                self.failed[name] = self.watcher.reason or "未发出任何消息"
            self.save_state()

            if sender.watcher.reason and any(
                k in (sender.watcher.reason or "")
                for k in ("切换", "目标进程", "标题不匹配", "速率护栏", "按F", "按下")
            ):
                print(f"  提前结束整批：{sender.watcher.reason}")
                break
            if self.sleeper.sleep(self.cfg.batch_gap) is False:
                break

        print("\n【批量结果】")
        print(f"  成功：{len(self.done)} 人")
        if self.failed:
            print(f"  失败：{len(self.failed)} 人")
            for name, reason in list(self.failed.items())[:10]:
                print(f"    - {name}：{reason}")
        print(f"  状态文件：{self.state_path}")
        print("  重新跑时加 --resume 会跳过已完成的人。")


# ============================ 消息构造 ============================
def build_messages(
    cfg: Config,
    count: Optional[int] = None,
    pools: Optional[List[List[str]]] = None,
    seed: Optional[int] = None,
    chat_name: str = "",
) -> List[str]:
    """按配置渲染出最终要发的消息列表。"""
    total = cfg.count if count is None else max(0, count)
    if total <= 0:
        return []

    blocks = split_blocks(cfg.content, cfg.split_lines)
    if not blocks or not any(b.strip() for b in blocks):
        return []
    blocks = expand_weights(blocks, cfg.weights)
    if not blocks:
        # 权重全 0 时 expand_weights 返回空；这里必须提前返回，
        # 否则下面 blocks[i % len(blocks)] 会 ZeroDivisionError。
        return []

    pool_sets = pools if pools is not None else load_pools(cfg.pool)
    base_seed = cfg.seed if seed is None else seed
    rng = random.Random(base_seed if base_seed else None)
    ctx = RenderContext(total=total, pools=pool_sets, rng=rng, chat_name=chat_name)

    out: List[str] = []
    for i in range(total):
        block = blocks[i % len(blocks)]
        ctx.index = i + 1
        ctx.now = datetime.now()
        text = render_template(block, ctx)
        text = apply_vary(text, cfg.vary, rng, i + 1)
        out.append(text)
    return out
# ============================ 日志 ============================
def setup_logging(verbose: bool, quiet: bool = False) -> Path:
    LOG_DIR.mkdir(parents=True, exist_ok=True)
    path = LOG_DIR / f"send_{datetime.now():%Y%m%d_%H%M%S}.log"
    handler = logging.FileHandler(path, encoding="utf-8")
    handler.setFormatter(
        logging.Formatter("%(asctime)s %(levelname)-7s %(message)s", "%H:%M:%S")
    )
    log.addHandler(handler)
    log.setLevel(logging.DEBUG if verbose else logging.INFO)
    if verbose and not quiet:
        console = logging.StreamHandler(sys.stderr)
        console.setFormatter(logging.Formatter("  [%(levelname)s] %(message)s"))
        log.addHandler(console)
    return path


# ============================ 命令行 ============================
EPILOG = """\
示例：
  python 轰炸.py                                  交互模式（控制台问答）
  python 轰炸.py --gui                            打开图形面板
  python 轰炸.py -c "测试" -n 20 -d 5 --target wechat
  python 轰炸.py -c "打卡 {n}/{total}" -n 10 -d 5 --target wechat --title-contains 文件传输助手
  python 轰炸.py -f 内容.txt --split-lines -n 50 -d 8 --jitter 3 --vary space
  python 轰炸.py -c "你好" -n 5 --window 09:00-18:00
  python 轰炸.py --batch 联系人.txt --per-contact 3 -d 8 --target wechat
  python 轰炸.py -c "测试" -n 5 --dry-run --preview 3
  python 轰炸.py --self-test
"""


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="轰炸",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description="前台窗口自动发送器：把内容粘贴到焦点输入框并发送。",
        epilog=EPILOG,
    )
    # --- 内容 ---
    g = p.add_argument_group("内容")
    g.add_argument("-c", "--content", help="发送内容（省略则读配置或交互输入）")
    g.add_argument("-f", "--file", help="从文本文件读取内容（UTF-8）")
    g.add_argument("--split-lines", action="store_true", help="按行拆分为多条轮流发送")
    g.add_argument("--pool", default=None, help="词库文件，逗号分隔；内容里用 {pool} {pool1} 取词")
    g.add_argument("--weights", default=None, help='多段内容权重，如 "3,1,1"')
    g.add_argument("--vary", default=None, choices=list(VARY_MODES),
                   help="重复文本微变异：none/space/zwj/both（第 1 条始终原样）")
    g.add_argument("--seed", type=int, default=None, help="固定随机种子，便于复现")

    # --- 节奏 ---
    g = p.add_argument_group("节奏")
    g.add_argument("-n", "--count", type=int, help="发送条数")
    g.add_argument("-d", "--delay", type=float, help="发送间隔秒数（默认 3.0）")
    g.add_argument("--settle", type=float, help="粘贴后回车前的最短等待秒数（默认 0.3）")
    g.add_argument("--jitter", type=float, help="间隔随机抖动幅度（秒，默认 1.0）")
    g.add_argument("--countdown", type=float, help="开始前倒计时秒数（默认 5）")
    g.add_argument("--press-key", default=None, help="发送键，支持组合键：enter / ctrl+enter / alt+s")
    g.add_argument("--window", default=None, help="允许发送的时段，如 09:00-18:00")
    g.add_argument("--outside-window", default=None, choices=["skip", "wait", "send"],
                   help="时段外怎么办：skip 直接退出 / wait 等到窗口打开 / send 照发")

    # --- 安全 ---
    g = p.add_argument_group("安全")
    g.add_argument("--target", default=None,
                   help="要求前台属于该进程才发送：wechat / qq / 自定义进程名（逗号分隔）")
    g.add_argument("--target-wait", type=float, default=None,
                   help="开始前等待切换到目标窗口的秒数（默认 15）")
    g.add_argument("--title-contains", default=None,
                   help="前台窗口标题必须包含（逗号分隔，任一命中；re: 前缀走正则）")
    g.add_argument("--title-exclude", default=None,
                   help="前台窗口标题命中即拒发（逗号分隔）")
    g.add_argument("--lock-window", action="store_true", help="前台窗口所属进程变化即中止")
    g.add_argument("--strict-window", action="store_true",
                   help="前台是客户端主窗口时直接拒发（主窗口标题不含会话名）")
    g.add_argument("--verify-first", action="store_true", help="发送首条后暂停确认")
    g.add_argument("--no-restore-clipboard", action="store_true", help="不恢复原剪贴板内容")
    g.add_argument("--no-clear-input", action="store_true",
                   help="粘贴前不清空输入框（默认会先 Ctrl+A + Delete，防止草稿被拼进去）")
    g.add_argument("--max-per-hour", type=int, default=None, help="滚动 1 小时上限（0 = 不限）")
    g.add_argument("--max-per-day", type=int, default=None, help="滚动 24 小时上限（0 = 不限）")
    g.add_argument("--max-per-chat-hour", type=int, default=None, help="同会话 1 小时上限（0 = 不限）")
    g.add_argument("--no-limits", action="store_true", help="关闭全部速率护栏（不建议）")
    g.add_argument("--backoff-on-fail", type=float, default=None, help="单条异常后的退避秒数")
    g.add_argument("--allow-multi", action="store_true", help="允许同时运行多个实例（关掉单实例锁）")

    # --- 批量 ---
    g = p.add_argument_group("批量")
    g.add_argument("--batch", default=None, help="联系人列表文件（每行一个，第一个逗号前是名字）")
    g.add_argument("--per-contact", type=int, default=None, help="每个联系人发几条（默认同 -n）")
    g.add_argument("--batch-gap", type=float, default=None, help="两个联系人之间的等待秒数")
    g.add_argument("--resume", action="store_true", help="按 state 文件续跑，跳过已完成的人")
    g.add_argument("--state", default=None, help="state 文件路径")
    g.add_argument("--search-hotkey", default=None, help="打开搜索的快捷键（默认 ctrl+f）")
    g.add_argument("--search-wait", type=float, default=None, help="输入名字后等搜索结果的秒数")
    g.add_argument("--open-wait", type=float, default=None, help="回车后等会话打开的秒数")
    g.add_argument("--skip-title-check", action="store_true",
                   help="批量时不校验窗口标题（危险，可能发错人）")

    # --- 运行方式 ---
    g = p.add_argument_group("运行方式")
    g.add_argument("--gui", action="store_true", help="打开图形面板")
    g.add_argument("--cli", action="store_true", help="强制走控制台模式")
    g.add_argument("--hotkey", default=None, choices=sorted(HOTKEY_TABLE),
                   help="中止热键（默认 f12）")
    g.add_argument("--dry-run", action="store_true", help="只打印执行计划，不实际操作")
    g.add_argument("--preview", type=int, default=None, help="打印前 N 条渲染后的内容")
    g.add_argument("--self-test", action="store_true", help="只跑内置自检，不发送")
    g.add_argument("-y", "--yes", action="store_true", help="跳过交互确认")
    g.add_argument("--no-save", action="store_true", help="不写回配置文件")
    g.add_argument("--no-install", action="store_true", help="依赖缺失时不自动安装")
    g.add_argument("-v", "--verbose", action="store_true", help="输出调试日志")
    g.add_argument("--version", action="version", version=f"{APP_NAME} {VERSION}")
    return p


def parse_args(argv: Optional[List[str]] = None) -> argparse.Namespace:
    return build_parser().parse_args(argv)


def apply_args(cfg: Config, args: argparse.Namespace) -> Config:
    if args.file:
        path = Path(args.file)
        try:
            cfg.content = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            print(f"文件不存在：{path}")
            sys.exit(2)
        except UnicodeDecodeError:
            print(f"文件不是 UTF-8 编码：{path}（请另存为 UTF-8）")
            sys.exit(2)
    if args.content is not None:
        cfg.content = args.content

    simple = (
        ("count", "count"), ("delay", "delay"), ("settle", "settle"),
        ("jitter", "jitter"), ("countdown", "countdown"),
        ("press_key", "press_key"), ("hotkey", "hotkey"),
        ("pool", "pool"), ("weights", "weights"), ("vary", "vary"),
        ("seed", "seed"), ("window", "window"),
        ("outside_window", "outside_window"),
        ("target", "target"), ("target_wait", "target_wait"),
        ("title_contains", "title_contains"), ("title_exclude", "title_exclude"),
        ("max_per_hour", "max_per_hour"), ("max_per_day", "max_per_day"),
        ("max_per_chat_hour", "max_per_chat_hour"),
        ("backoff_on_fail", "backoff_on_fail"),
        ("batch", "batch"), ("per_contact", "per_contact"),
        ("batch_gap", "batch_gap"), ("state", "state"),
        ("search_hotkey", "search_hotkey"), ("search_wait", "search_wait"),
        ("open_wait", "open_wait"), ("preview", "preview"),
    )
    for arg_name, field_name in simple:
        value = getattr(args, arg_name, None)
        if value is not None:
            setattr(cfg, field_name, value)

    if args.split_lines:
        cfg.split_lines = True
    if args.no_restore_clipboard:
        cfg.restore_clipboard = False
    if args.no_clear_input:
        cfg.clear_input = False
    if args.no_limits:
        cfg.max_per_hour = cfg.max_per_day = cfg.max_per_chat_hour = 0
    cfg.dry_run = bool(args.dry_run)
    cfg.skip_confirm = bool(args.yes)
    cfg.lock_window = bool(args.lock_window) or cfg.lock_window
    cfg.strict_window = bool(args.strict_window) or cfg.strict_window
    cfg.verify_first = bool(args.verify_first) or cfg.verify_first
    cfg.allow_multi = bool(args.allow_multi)
    cfg.resume = bool(args.resume) or cfg.resume
    cfg.skip_title_check = bool(args.skip_title_check) or cfg.skip_title_check
    cfg.save_config = not args.no_save
    return cfg


def validate(cfg: Config) -> None:
    cfg.press_key = (cfg.press_key or "enter").strip().lower()
    if not cfg.content.strip():
        print("错误：发送内容为空。用 -c 指定内容，或 -f 指定文件。")
        sys.exit(2)
    if cfg.count < 1:
        print("错误：条数至少为 1。")
        sys.exit(2)
    if cfg.delay < 0 or cfg.settle < 0 or cfg.jitter < 0:
        print("错误：间隔/等待时间不能为负。")
        sys.exit(2)
    if cfg.vary not in VARY_MODES:
        print(f"错误：--vary 只能是 {'/'.join(VARY_MODES)}")
        sys.exit(2)
    if cfg.window and parse_window(cfg.window) is None:
        print(f"错误：--window {cfg.window!r} 格式不对，应形如 09:00-18:00")
        sys.exit(2)
    if cfg.target and not target_processes(cfg.target):
        print(f"错误：无法解析 --target {cfg.target!r}")
        sys.exit(2)
    if cfg.jitter > cfg.delay and cfg.delay > 0:
        print("  ! 抖动幅度大于间隔，部分间隔可能被压到 0。")

    # 这一条不是审美问题：公开风控资料里，1 秒级恒定间隔是最危险的一档配置
    if cfg.delay < 2.5:
        print("  ! 间隔 < 2.5 秒：公开资料里没有支持这个节奏安全的证据，"
              "建议 >= 5 秒并配合 --jitter。")
    if not cfg.title_contains and cfg.target and not cfg.batch:
        print("  · 提示：只校验进程挡不住在微信内部切错聊天窗口；"
              "加 --title-contains 会话名 更稳（微信需把会话拉成独立聊天窗）。")


def estimate_seconds(cfg: Config, count: int) -> float:
    interval = expected_interval(cfg.delay, cfg.jitter)
    per_msg = cfg.settle + 0.05
    return max(0.0, (count - 1) * interval + count * per_msg)


def print_plan(cfg: Config, messages: List[str], log_path: Path) -> None:
    total_chars = sum(len(m) for m in messages)
    est = estimate_seconds(cfg, len(messages))
    first = (messages[0].splitlines() or [""])[0]
    print(f"\n【执行计划】{APP_NAME} v{VERSION}")
    print(f"  内容：{first[:40]!r}" + (" …" if "\n" in messages[0] else ""))
    print(f"  条数：{len(messages)}  字符总量：{total_chars}")
    if len(set(messages)) > 1:
        print(f"  不同内容：{len(set(messages))} 种")
    print(f"  间隔：{cfg.delay:.2f}s" + (f" ±{cfg.jitter:.2f}s" if cfg.jitter else "")
          + f"（期望 {expected_interval(cfg.delay, cfg.jitter):.2f}s）")
    print(f"  预计耗时：约 {fmt_duration(est)}")
    print(f"  发送键：{describe_chord(parse_chord(cfg.press_key))}")
    print(f"  中止方式：{cfg.hotkey.upper()} / 鼠标左上角 / Ctrl+C")
    if cfg.target:
        print(f"  目标进程：{cfg.target}（不匹配则不发，最多等 {cfg.target_wait:.0f}s）")
    if cfg.title_contains:
        print(f"  标题必须包含：{cfg.title_contains}")
    if cfg.title_exclude:
        print(f"  标题排除：{cfg.title_exclude}")
    if cfg.pool:
        print(f"  词库：{cfg.pool}")
    if cfg.vary != "none":
        print(f"  文本变异：{cfg.vary}")
    if cfg.window:
        print(f"  允许时段：{cfg.window}（时段外 {cfg.outside_window}）")
    limits = []
    if cfg.max_per_hour:
        limits.append(f"{cfg.max_per_hour}/时")
    if cfg.max_per_day:
        limits.append(f"{cfg.max_per_day}/天")
    if cfg.max_per_chat_hour:
        limits.append(f"{cfg.max_per_chat_hour}/时/会话")
    print(f"  速率护栏：{'、'.join(limits) if limits else '已关闭'}")
    print(f"  剪贴板：{'结束后恢复' if cfg.restore_clipboard else '不恢复'}")
    print(f"  日志：{log_path}")


# ============================ 自检 ============================
def self_test() -> int:
    """不碰键鼠的自检，用来确认 exe 打出来是好的。"""
    import io

    checks: List[Tuple[str, bool, str]] = []

    def check(name: str, got, want) -> None:
        ok = got == want
        checks.append((name, ok, "" if ok else f"得到 {got!r}，期望 {want!r}"))

    check("parse_chord enter", parse_chord("enter"), ["enter"])
    check("parse_chord Ctrl+Enter", parse_chord("Ctrl+Enter"), ["ctrl", "enter"])
    check("target wechat", target_processes("wechat"), {"weixin.exe", "wechat.exe"})
    check("title 命中", title_matches("文件传输助手 - 微信", ["文件传输助手"]), True)
    check("title 未命中", title_matches("微信", ["文件传输助手"]), False)
    check("title 正则", title_matches("张三", ["re:^张"]), True)
    check("expected_interval 无抖动", round(expected_interval(3, 0), 3), 3.0)
    check("expected_interval 抖动小于间隔", round(expected_interval(3, 1), 3), 3.0)
    check("window 解析", parse_window("09:00-18:00"), (540, 1080))
    check("window 跨零点", in_window(datetime(2026, 1, 1, 23, 30), (1320, 360)), True)
    check("window 时段外", in_window(datetime(2026, 1, 1, 20, 0), (540, 1080)), False)
    check("coerce bool false", _coerce_like(True, "false"), False)
    check("coerce bool true", _coerce_like(False, "YES"), True)
    check("coerce int", _coerce_like(3, "12"), 12)

    cfg = Config(content="x", count=3)
    ctx = RenderContext(index=7, total=20, rng=random.Random(1))
    check("{n}", render_template("{n}", ctx), "7")
    check("{n:03d}", render_template("{n:03d}", ctx), "007")
    check("{total}", render_template("{total}", ctx), "20")
    check("转义 {{", render_template("{{n}}", ctx), "{n}")
    check("rand 取值域", render_template("{rand:a|b}", ctx) in ("a", "b"), True)
    check("randint 区间", 1 <= int(render_template("{randint:1-5}", ctx)) <= 5, True)
    check("未知占位符保留", render_template("{nope}", ctx), "{nope}")

    blocks = split_blocks("第一段\n---\n第二段", False)
    check("split_blocks", blocks, ["第一段", "第二段"])
    check("expand_weights", expand_weights(["a", "b"], "2,1"), ["a", "a", "b"])
    check("vary 第 1 条不变", apply_vary("abc", "space", random.Random(0), 1), "abc")

    msgs = build_messages(Config(content="hi {n}", count=3))
    check("build_messages 渲染", msgs, ["hi 1", "hi 2", "hi 3"])

    gov = RateGovernor(per_hour=2, per_day=10, per_chat_hour=1)
    gov.record("a")
    check("护栏 单会话", bool(gov.check("a")), True)
    check("护栏 其它会话不受影响", gov.check("b"), None)

    if IS_WIN:
        try:
            from ctypes import wintypes  # noqa: F401
            check("GetForegroundWindow 可调用", isinstance(get_foreground_window(), tuple), True)
        except Exception as exc:
            checks.append(("GetForegroundWindow 可调用", False, str(exc)))

    failed = [c for c in checks if not c[1]]
    for name, ok, detail in checks:
        print(f"  {'✓' if ok else '✗'} {name}" + (f"  {detail}" if detail else ""))
    print(f"\n自检：{len(checks) - len(failed)}/{len(checks)} 通过")
    return 0 if not failed else 1


# ============================ 图形面板 ============================
_SKIP_FINAL_PROMPT = False


def run_gui(argv: Optional[List[str]] = None) -> int:
    """tkinter 面板。GUI 只负责单人发送；批量仍走命令行。"""
    import queue
    import threading

    global _SKIP_FINAL_PROMPT
    _SKIP_FINAL_PROMPT = True      # 面板关掉后不要再弹"按回车键关闭窗口"

    try:
        import tkinter as tk
        from tkinter import messagebox, ttk
    except Exception as exc:
        print(f"当前 Python 没有可用的 tkinter（{exc}）。改用命令行模式：轰炸.exe --cli")
        return 2

    cfg0 = apply_args(load_config(), parse_args(argv or []))
    q: "queue.Queue" = queue.Queue()

    # 面板也要单实例：两个面板同时点开始会互相抢键盘
    lock = SingleInstance()
    if not lock.acquired and not cfg0.allow_multi:
        print("已经有一个实例在运行。要并行，加 --allow-multi。")
        return 3

    class QueueLogHandler(logging.Handler):
        def emit(self, record: logging.LogRecord) -> None:
            try:
                q.put(("log", self.format(record)))
            except Exception:
                pass

    root = tk.Tk()
    root.title(f"{APP_NAME} v{VERSION}")
    root.geometry("900x780")
    root.minsize(820, 700)

    state = {"running": False, "watcher": None, "thread": None}

    # ---- 顶部：目标 ----
    top = ttk.LabelFrame(root, text="目标")
    top.pack(fill="x", padx=10, pady=(10, 6))
    target_var = tk.StringVar(value=cfg0.target or "微信")
    title_var = tk.StringVar(value=cfg0.title_contains)
    ttk.Label(top, text="客户端").grid(row=0, column=0, padx=(8, 2), pady=6, sticky="e")
    ttk.Combobox(top, textvariable=target_var, width=10,
                 values=["微信", "QQ", "不限制"]).grid(
        row=0, column=1, padx=(0, 12), pady=6, sticky="w")
    ttk.Label(top, text="会话名").grid(row=0, column=2, padx=(8, 2), pady=6, sticky="e")
    ttk.Entry(top, textvariable=title_var, width=18).grid(
        row=0, column=3, padx=(0, 10), pady=6, sticky="we")
    top.columnconfigure(3, weight=1)

    # ---- 内容 ----
    box = ttk.LabelFrame(root, text="内容（可用 {n} {time} {rand:a|b} {pool} 等占位符）")
    box.pack(fill="both", expand=False, padx=10, pady=6)
    text = tk.Text(box, height=5, wrap="word")
    text.insert("1.0", cfg0.content)
    text.pack(fill="both", expand=True, padx=8, pady=8)

    # ---- 参数 ----
    par = ttk.LabelFrame(root, text="节奏")
    par.pack(fill="x", padx=10, pady=6)
    count_var = tk.StringVar(value=str(cfg0.count))
    delay_var = tk.StringVar(value=str(cfg0.delay))
    jitter_var = tk.StringVar(value=str(cfg0.jitter))
    countdown_var = tk.StringVar(value=str(int(cfg0.countdown)))
    key_var = tk.StringVar(value=cfg0.press_key)
    vary_var = tk.StringVar(value=cfg0.vary)
    split_var = tk.BooleanVar(value=cfg0.split_lines)
    restore_var = tk.BooleanVar(value=cfg0.restore_clipboard)
    verify_var = tk.BooleanVar(value=cfg0.verify_first)

    row0 = ttk.Frame(par)
    row0.pack(fill="x", padx=6, pady=(6, 0))

    def field(parent, col, label, var, width=8):
        ttk.Label(parent, text=label).grid(row=0, column=col * 2, padx=(12, 3), pady=2, sticky="e")
        ttk.Entry(parent, textvariable=var, width=width).grid(
            row=0, column=col * 2 + 1, padx=(0, 2), pady=2, sticky="w")

    field(row0, 0, "条数", count_var)
    field(row0, 1, "间隔(秒)", delay_var)
    field(row0, 2, "抖动(秒)", jitter_var)
    field(row0, 3, "倒计时(秒)", countdown_var)

    row1 = ttk.Frame(par)
    row1.pack(fill="x", padx=6, pady=(4, 0))
    ttk.Label(row1, text="发送键").pack(side="left", padx=(10, 3))
    ttk.Combobox(row1, textvariable=key_var, width=12,
                 values=["enter", "ctrl+enter", "alt+s", "shift+enter"]).pack(
        side="left", padx=(0, 14))
    ttk.Label(row1, text="变异").pack(side="left", padx=(10, 3))
    ttk.Combobox(row1, textvariable=vary_var, width=8,
                 values=list(VARY_MODES)).pack(side="left", padx=(0, 14))

    row2 = ttk.Frame(par)
    row2.pack(fill="x", padx=6, pady=(2, 6))
    ttk.Checkbutton(row2, text="按行拆分", variable=split_var).pack(side="left", padx=(10, 8))
    ttk.Checkbutton(row2, text="结束后恢复剪贴板", variable=restore_var).pack(side="left", padx=8)
    ttk.Checkbutton(row2, text="首条后暂停确认", variable=verify_var).pack(side="left", padx=8)

    # ---- 按钮 ----
    bar = ttk.Frame(root)
    bar.pack(fill="x", padx=10, pady=4)
    start_btn = ttk.Button(bar, text="开始")
    stop_btn = ttk.Button(bar, text="停止", state="disabled")
    prev_btn = ttk.Button(bar, text="预览")
    start_btn.pack(side="left", padx=(0, 6))
    stop_btn.pack(side="left", padx=6)
    prev_btn.pack(side="left", padx=6)
    ttk.Label(bar, text=f"中止：{cfg0.hotkey.upper()} / 鼠标左上角").pack(side="right")

    progress = ttk.Progressbar(root, mode="determinate", maximum=100)
    progress.pack(fill="x", padx=10, pady=(6, 2))
    status = ttk.Label(root, text="待机")
    status.pack(fill="x", padx=12)

    logbox = tk.Text(root, height=9, state="disabled", wrap="none")
    logbox.pack(fill="both", expand=True, padx=10, pady=(6, 10))

    def append_log(line: str) -> None:
        logbox.configure(state="normal")
        logbox.insert("end", line.rstrip() + "\n")
        logbox.see("end")
        logbox.configure(state="disabled")

    def collect() -> Config:
        cfg = Config()
        for k, v in asdict(cfg0).items():
            setattr(cfg, k, v)
        cfg.content = text.get("1.0", "end").rstrip("\n")
        cfg.count = int(float(count_var.get()))
        cfg.delay = float(delay_var.get())
        cfg.jitter = float(jitter_var.get())
        cfg.countdown = float(countdown_var.get())
        cfg.press_key = key_var.get()
        cfg.vary = vary_var.get()
        cfg.split_lines = bool(split_var.get())
        cfg.restore_clipboard = bool(restore_var.get())
        cfg.verify_first = bool(verify_var.get())
        cfg.title_contains = title_var.get().strip()
        target = target_var.get().strip()
        cfg.target = "" if target in ("", "不限制") else target
        cfg.batch = ""
        cfg.dry_run = False
        cfg.skip_confirm = True
        cfg.save_config = True
        return cfg

    def on_progress(done: int, total: int, eta: str) -> None:
        q.put(("progress", (done, total, eta)))

    def worker(cfg: Config, messages: List[str], watcher: AbortWatcher) -> None:
        governor = RateGovernor(cfg.max_per_hour, cfg.max_per_day, cfg.max_per_chat_hour)
        sender = Sender(cfg, messages, watcher, governor=governor,
                        progress_cb=on_progress, quiet=True)
        try:
            sender.run()
        except Exception as exc:
            q.put(("log", f"异常：{exc}"))
        finally:
            q.put(("done", None))

    def do_start() -> None:
        if state["running"]:
            return
        try:
            cfg = collect()
        except ValueError as exc:
            messagebox.showerror("参数有误", f"数字格式不对：{exc}")
            return
        if not cfg.content.strip():
            messagebox.showerror("内容为空", "请先填发送内容。")
            return
        try:
            messages = build_messages(cfg)
        except Exception as exc:
            messagebox.showerror("内容有误", str(exc))
            return
        if not messages:
            messagebox.showerror("内容为空", "拆分后没有有效内容。")
            return

        watcher = AbortWatcher(cfg.hotkey)
        state["watcher"] = watcher
        state["running"] = True
        start_btn.configure(state="disabled")
        stop_btn.configure(state="normal")
        status.configure(text=f"准备发送 {len(messages)} 条，请切到目标窗口…")
        progress.configure(value=0, maximum=len(messages))
        if cfg.target or cfg.title_contains:
            append_log(f"等待前台切到目标（最多 {cfg.target_wait:.0f}s）…")
        else:
            append_log(f"{int(cfg.countdown)} 秒后开始，请立刻切到目标窗口。")
        th = threading.Thread(target=worker, args=(cfg, messages, watcher), daemon=True)
        state["thread"] = th
        th.start()

    def do_stop() -> None:
        watcher = state["watcher"]
        if watcher:
            watcher.stop("面板上点了停止")
            status.configure(text="正在停止…")

    def do_preview() -> None:
        try:
            cfg = collect()
            messages = build_messages(cfg)
        except Exception as exc:
            messagebox.showerror("预览失败", str(exc))
            return
        if not messages:
            messagebox.showinfo("预览", "没有内容。")
            return
        head = messages[:5]
        body = "\n".join(f"{i + 1}. {m}" for i, m in enumerate(head))
        messagebox.showinfo(
            "预览（前 5 条）",
            f"共 {len(messages)} 条\n\n{body}" + ("\n…" if len(messages) > 5 else ""),
        )

    def pump() -> None:
        try:
            while True:
                kind, payload = q.get_nowait()
                if kind == "log":
                    append_log(str(payload))
                elif kind == "progress":
                    done, total, eta = payload
                    progress.configure(value=done, maximum=max(1, total))
                    status.configure(text=f"{done}/{total}  剩余约 {eta}")
                elif kind == "done":
                    state["running"] = False
                    start_btn.configure(state="normal")
                    stop_btn.configure(state="disabled")
                    status.configure(text="已结束")
        except queue.Empty:
            pass
        root.after(120, pump)

    # 日志转进面板，同时照常写日志文件（面板跑完也能查）
    try:
        log_path = setup_logging(cfg0.verbose, quiet=True)
    except Exception:
        log_path = None
    handler = QueueLogHandler()
    handler.setFormatter(logging.Formatter("%(asctime)s %(message)s", "%H:%M:%S"))
    log.addHandler(handler)
    log.setLevel(logging.INFO)

    start_btn.configure(command=do_start)
    stop_btn.configure(command=do_stop)
    prev_btn.configure(command=do_preview)
    root.protocol("WM_DELETE_WINDOW",
                  lambda: (do_stop(), root.destroy()) if state["running"] else root.destroy())

    append_log(f"{APP_NAME} v{VERSION} 已就绪。")
    if log_path:
        append_log(f"日志：{log_path}")
    append_log("用法：填内容 → 点开始 → 在倒计时内切到聊天窗口 → 发送中不要动键鼠。")
    if cfg0.title_contains == "":
        append_log("提示：填「会话名」会额外校验窗口标题，这是防止在微信里切错人的关键一步。")
    pump()
    try:
        root.mainloop()
    finally:
        log.removeHandler(handler)
        lock.release()
    return 0


# ============================ 时段等待 ============================
def wait_for_window(cfg: Config, watcher: AbortWatcher) -> bool:
    """时段外按配置处理。返回是否可以继续发送。"""
    span = parse_window(cfg.window)
    if span is None or in_window(datetime.now(), span):
        return True
    if cfg.outside_window == "send":
        print(f"  ! 当前不在允许时段 {cfg.window}，按 --outside-window send 照发。")
        return True
    if cfg.outside_window == "skip":
        print(f"当前不在允许时段 {cfg.window}，已跳过本次运行。")
        return False
    sleeper = Sleeper(watcher)
    print(f"当前不在允许时段 {cfg.window}，等待时段开启（Ctrl+C 可中断）…")
    while not in_window(datetime.now(), span):
        if watcher.poll():
            return False
        if not sleeper.sleep(min(30.0, 60.0)):
            return False
    return True


# ============================ 主程序 ============================
def main(argv: Optional[List[str]] = None) -> int:
    enable_utf8_console()
    if sys.version_info < MIN_PY:
        print(f"需要 Python {'.'.join(map(str, MIN_PY))}+，当前 {sys.version.split()[0]}")
        return 1

    argv = list(sys.argv[1:] if argv is None else argv)
    args = parse_args(argv)

    if args.self_test:
        return self_test()

    # 双击 exe（无参数）默认开面板；源码运行保持控制台交互
    want_gui = args.gui or (not args.cli and FROZEN and not argv)
    if want_gui:
        return run_gui(argv)

    lock = SingleInstance()
    if not lock.acquired and not args.allow_multi:
        print("已经有一个实例在运行。同时跑两个会互相抢键盘，内容可能打到错误的窗口。")
        print("确认要并行，加 --allow-multi。")
        return 3

    try:
        log_path = setup_logging(args.verbose)
        cfg = apply_args(load_config(), args)

        if not cfg.skip_confirm and sys.stdin.isatty() and not cfg.batch:
            if not args.content and not args.file:
                print("\n【参数设置】（直接回车沿用配置文件中的值）")
                cfg.content = ask("发送内容") or cfg.content
                cfg.count = ask_int("发送条数", cfg.count, 1, 1_000_000)
                cfg.delay = ask_float("发送间隔（秒）", cfg.delay, 0.0, 3600.0)

        validate(cfg)
        watcher = AbortWatcher(cfg.hotkey)

        if not cfg.dry_run:
            ensure_dependencies(auto_install=not args.no_install)
            if not wait_for_window(cfg, watcher):
                return 0

        if cfg.batch:
            return run_batch(cfg, args, watcher, log_path)

        messages = build_messages(cfg)
        if not messages:
            print("错误：拆分后没有任何有效行。")
            return 2

        print_plan(cfg, messages, log_path)
        if cfg.preview:
            print(f"\n【预览前 {min(cfg.preview, len(messages))} 条】")
            for i, m in enumerate(messages[: cfg.preview], start=1):
                print(f"  {i}. {m!r}")
        if cfg.dry_run:
            print("\n[dry-run] 未执行任何鼠标键盘操作。")
            return 0

        if not cfg.skip_confirm:
            if not sys.stdin.isatty():
                print("非交互环境无法确认，请加 -y 跳过确认。")
                return 2
            answer = ask("\n确认开始？输入 YES 继续", "")
            if answer.upper() != "YES":
                print("已取消。")
                return 0

        print("\n【准备】请立刻切换到目标聊天窗口，让输入框获得焦点。")
        print("      执行期间不要动鼠标键盘。")
        warn_integrity(cfg)
        governor = RateGovernor(cfg.max_per_hour, cfg.max_per_day, cfg.max_per_chat_hour)
        sender = Sender(cfg, messages, watcher, governor=governor)
        try:
            sender.run()
        except FailSafe:
            print("\n检测到 FailSafe（鼠标位于屏幕左上角），已停止。")

        if cfg.save_config:
            save_config(cfg)
        print(f"\n日志已写入：{log_path}")
        return 0
    finally:
        lock.release()


def warn_integrity(cfg: Config) -> None:
    """提醒 UIPI 风险：目标以更高权限运行时 SendInput 会静默失效。"""
    if not IS_WIN:
        return
    try:
        title, pid = get_foreground_window()
    except Exception:
        return
    level = integrity_level(pid)
    mine = self_integrity()
    if level is not None and mine is not None and level > mine:
        print("  ! 目标窗口以更高权限运行（UIPI）。SendInput 会被系统静默丢弃，"
              "表现为“报成功但一个字没发”。请以管理员身份运行本工具。")


def run_batch(cfg: Config, args: argparse.Namespace, watcher: AbortWatcher, log_path: Path) -> int:
    try:
        load_contacts(cfg.batch)
    except FileNotFoundError as exc:
        print(f"错误：{exc}")
        return 2
    if not cfg.target:
        print("  ! 批量模式没有设置 --target：一旦切错窗口会发到别处。"
              "强烈建议加 --target wechat 或 qq。")
    print(f"\n【批量模式】{APP_NAME} v{VERSION}")
    print(f"  联系人：{cfg.batch}")
    print(f"  目标进程：{cfg.target or '不限'}")
    print(f"  每人条数：{cfg.per_contact or cfg.count}  间隔 {cfg.delay:.2f}s ±{cfg.jitter:.2f}s")
    print(f"  标题校验：{'关闭（危险）' if cfg.skip_title_check else '开启'}")
    print(f"  日志：{log_path}")
    if cfg.dry_run:
        try:
            names = load_contacts(cfg.batch)
        except FileNotFoundError:
            return 2
        per = cfg.per_contact or cfg.count
        print(f"\n[dry-run] 将依次处理 {len(names)} 人，共约 {len(names) * per} 条：")
        for i, n in enumerate(names[:20], start=1):
            print(f"  {i}. {n}")
        if len(names) > 20:
            print(f"  … 还有 {len(names) - 20} 人")
        print(f"  预计耗时：约 {fmt_duration(len(names) * (per * expected_interval(cfg.delay, cfg.jitter) + cfg.batch_gap))}")
        return 0
    if not cfg.skip_confirm:
        if not sys.stdin.isatty():
            print("非交互环境无法确认，请加 -y 跳过确认。")
            return 2
        answer = ask("\n确认开始批量发送？输入 YES 继续", "")
        if answer.upper() != "YES":
            print("已取消。")
            return 0
    gov = RateGovernor(cfg.max_per_hour, cfg.max_per_day, cfg.max_per_chat_hour)
    batch = BatchSender(cfg, watcher, gov)
    try:
        batch.run()
    except KeyboardInterrupt:
        print("\n已中断。")
    if cfg.save_config:
        save_config(cfg)
    print(f"\n日志已写入：{log_path}")
    return 0


if __name__ == "__main__":
    # 双击 exe 时没有命令行参数，结束后停住窗口，否则控制台一闪就关
    interactive_exit = FROZEN and not sys.argv[1:]
    code = 0
    try:
        code = main()
    except KeyboardInterrupt:
        print("\n已中断。")
        code = 130
    except SystemExit as exc:  # validate/parse_args 里的 sys.exit
        code = exc.code if isinstance(exc.code, int) else 1
    except Exception:  # 双击运行时别让 traceback 一闪而过
        import traceback

        traceback.print_exc()
        code = 1
    finally:
        if interactive_exit and not _SKIP_FINAL_PROMPT:
            try:
                input("\n按回车键关闭窗口…")
            except (EOFError, KeyboardInterrupt):
                pass
    sys.exit(code)
