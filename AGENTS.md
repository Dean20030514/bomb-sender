# 轰炸 —— 项目指令

Windows 单文件键盘自动发送器。给本人设备上的自动化研究、以及经对方同意的通信测试用。

现在有**两个实现**，行为必须保持一致：

| 实现 | 入口 | 产物 | 状态 |
|---|---|---|---|
| Rust（主） | `rs/src/`（crate `bomb`） | `轰炸-rs.exe`，1.47 MB，无运行时 | v3.0，逻辑层已与 Python 版对齐 |
| Python（参考实现） | `轰炸.py`（单文件，纯 ctypes） | `轰炸.exe` / `轰炸-cli.exe` | v2.3，功能最全（含 tkinter 面板） |

**改任何一侧的行为，都要同步另一侧，并让 `tools/golden.py` 保持 25/25。**

## 命令

```powershell
# Rust
.\build-rs.ps1                                # cargo build --release -j 4，复制到项目根，跑自检
cd rs; cargo test -j 4                        # 25 个单元测试
cd rs; cargo build --release -j 4

# Python
python 轰炸.py --self-test                    # 32 项，不碰键鼠
python -m unittest discover -s tests -v       # 174 个用例
.\build.ps1 -Target both                      # 打 轰炸.exe + 轰炸-cli.exe

# 两个实现的等价性（最重要的一条检查）
python tools/golden.py                        # 25 组参数逐字节比对 --dry-run 输出
```

跑真实发送前先 `--dry-run --preview` 看渲染出来的到底是什么。

## 不明显的约束

- **Rust 侧不引 `windows` crate**。`w32/ffi.rs` 里手写 20 来个 `extern "system"`
  声明，与 Python 版 ctypes 一一对应。crate 版本间签名漂移大，而这里用不到它的封装。
- **`GetConsoleWindow` 在 kernel32，不在 user32**。挂错 DLL 会 `AttributeError`（踩过）。
- **`OpenClipboard` 必须传真实 HWND**。传 NULL 后 `EmptyClipboard` 会把 owner 置空，
  按文档接下来的 `SetClipboardData` 直接失败（Python 版踩过，两侧都已修）。
- **`SendInput` 被 UIPI 挡下时不报错、返回值也正常**，只是什么都没发生。
  两侧都有完整性级别预检（`integrity_level` / `self_integrity`）。
- **给 ctypes 函数设 `argtypes`**（仅 Python 侧）。不设会把 64 位指针截成 32 位，
  `_token_integrity` 曾经因此静默返回 0。
- **微信 4.x 主窗口标题只有「微信」，不含会话名**。标题校验只在独立聊天窗
  （类名 `mmui::ChatSingleWindow`）上成立；`is_main_window()` 负责识别盲发场景。
- **粘贴前要清空输入框**（`Ctrl+A` + `Delete` 两遍），否则上一轮残留或用户草稿会被拼进来。
- **相对路径解析基准**：两种实现都相对**程序所在目录**解析 `--pool` / `--batch`。
  `轰炸-rs.exe` 必须和 `轰炸.py` 放在同一目录，否则这两个参数找不到文件（黄金对照
  就是靠 `build-rs.ps1` 把产物复制到项目根才对齐的）。
- **配置值类型**（Python 侧）走 `_coerce_like`，不要用 `type(old)(value)`：
  后者会把配置里的 `"false"` 变成 `True`。Rust 侧由 serde 强类型保证。
- **`expand_weights` 全 0 返回空列表**，`build_messages` 必须提前返回：
  否则 `blocks[i % len(blocks)]` 会 ZeroDivisionError（Python 版曾经如此）。
- **Python 侧的 `log.warning` 只写日志文件**，加 `-v` 才打到 stderr。Rust 版同此行为，
  否则黄金对照会因多一行 stderr 而失败。

## 人类裁决

- **2026-12-09：核心改用 Rust**（`~/.dsh/AGENTS.md` 的编程语言一节）。
  范围：注入层、窗口识别、配置、模板、护栏、发送核心、批量、CLI。
  GUI 留作第二步，当前仍只有 Python 版有 tkinter 面板。
  验收方式已定：173→174 个 Python 断言 + 25 组黄金对照逐字节比对。
- **2026-12-09：默认节奏 3.0 秒 ±1.0**，低于 2.5 秒时警告。依据见 `docs/风控调研.md`。
  **速率护栏默认开启**（60/时、200/24时、30/时/会话，滚动窗口），要关是 `--no-limits`。
- 双击 exe 默认开图形面板（仅 Python 版），控制台问答降级为 `--cli`。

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
