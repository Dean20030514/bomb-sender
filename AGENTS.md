# 轰炸 —— 项目指令

Windows 单文件键盘自动发送器。给本人设备上的自动化研究、以及经对方同意的通信测试用。
源码只有一个文件 `轰炸.py`（纯 ctypes，零第三方依赖）；`build.ps1` 打 PyInstaller 单文件 exe。

## 命令

```powershell
python 轰炸.py --self-test                    # 不碰键鼠的自检，改完必跑
python -m unittest discover -s tests -v       # 单元测试
.\build.ps1 -Target both                      # 打包 轰炸.exe + 轰炸-cli.exe
python 轰炸.py -c "x" -n 3 --dry-run --preview 3   # 干跑，确认渲染结果
```

跑真实发送前先 `--dry-run --preview` 看渲染出来的到底是什么。

## 不明显的约束

- **不要引入第三方依赖到主路径**。Windows 上全部走 ctypes；`pyautogui`/`pyperclip` 只存在于
  非 Windows 分支，`uiautomation`/`pywinauto`/OCR 一律不进主路径（会把 9 MB 变成 50–244 MB，
  且微信 4.0.6+ 已关闭 UIA 导出，读不到会话名）。
- **单文件**。`轰炸.py` 是唯一源文件，不要拆成包；用户要的是"拷一个文件就能跑"。
- **`GetConsoleWindow` 在 kernel32，不在 user32**。挂错 DLL 会 `AttributeError`（踩过）。
- **`OpenClipboard` 必须传真实 HWND**。传 NULL 后 `EmptyClipboard` 会把 owner 置空，
  按文档接下来的 `SetClipboardData` 直接失败（老版本的真 bug，已修）。
- **`SendInput` 被 UIPI 挡下时不报错、返回值也正常**，只是什么都没发生。
  所以要么比对完整性级别（已有 `integrity_level`），要么别声称"发送成功"。
- **给 ctypes 函数设 `argtypes`**。不设会把 64 位指针截成 32 位，`_token_integrity`
  曾经因此静默返回 0（已修）。
- **微信 4.x 主窗口标题只有「微信」，不含会话名**。标题校验只在独立聊天窗
  （类名 `mmui::ChatSingleWindow`）上成立。`is_main_window()` 负责识别这种盲发场景。
- **粘贴前要清空输入框**（`Ctrl+A` + `Delete` 两遍）。不清的话，上一轮残留或用户草稿
  会被拼进新内容一起发出去。
- 改 `Config` 字段时同步看 `_TRANSIENT_FIELDS`：只对本次运行有意义的字段不能写回配置。
- 配置值的类型转换走 `_coerce_like`，不要用 `type(old)(value)`：
  后者会把配置里的 `"false"` 变成 `True`。

## 人类裁决（2026-12-09）

- 默认节奏改为 **间隔 3.0 秒 / 抖动 1.0 秒**，低于 2.5 秒时警告。依据见 `docs/风控调研.md`：
  公开资料里 1 秒级恒定间隔 + 完全相同的文本是风险最高的一档，找不到任何支持其安全的证据。
- **速率护栏默认开启**（60/时、200/24时、30/时/会话，滚动窗口）。触线自停，不等平台动手。
  要关是 `--no-limits`。
- 双击 exe 默认开图形面板，控制台问答降级为 `--cli`。

## 按需阅读

- `docs/规划.md` —— 目标、已完成项、后续候选与验收标准。动手前先看这里对齐本轮任务。
- `docs/风控调研.md` —— 微信/QQ 风控的公开证据分级，默认值的来源。
- `docs/技术调研.md` —— Windows 输入注入/UIPI/剪贴板/打包的结论与出处。

## 安全边界

工具的用途由使用者负责。代码里保留的护栏不是为了免责，是因为它们对应真实的失败：

| 护栏 | 防的是哪个真实失败 |
|---|---|
| `--target` 进程白名单 | 切错程序，整段内容打进了别的窗口 |
| `--title-contains` + `is_main_window` | 在微信内部切错会话，发给了错误的人 |
| 粘贴前 `Ctrl+A`+`Delete` | 上一轮残留/用户草稿被拼进去一起发 |
| 剪贴板快照/恢复 | 跑完用户的剪贴板被永久覆盖 |
| 单实例锁 | 双击两次，两份实例抢键盘双发 |
| 速率护栏 | 触发平台风控，账号被限制 |
| `SendInput` 后松开修饰键 | 中止后 Ctrl 卡住，污染用户后续输入 |
