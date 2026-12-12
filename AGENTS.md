# 轰炸 —— 项目指令

Windows 单文件键盘自动发送器。给本人设备上的自动化研究、以及经对方同意的通信测试用。

**只有一份实现**：Rust（`rs/src/`，crate `bomb`），产物 `轰炸.exe` 约 1.72 MB，
无运行时、无第三方依赖、面板与命令行同一个 exe。

> 历史：v2.1–v3.1 期间有一个 Python 单文件参考实现（`轰炸.py`）作为行为基准，
> 两侧由 `tools/golden.py` 逐字节对照。v3.2（2026-12-09）按用户裁决删除，
> 行为基准改为 `rs/tests/golden/` 的 25 份快照，由 `cargo test` 守护。
> 需要旧实现时从 git 历史取（`git show 284662e:轰炸.py`）。

## 命令

```powershell
.\build-rs.ps1                                # cargo build --release -j 4 → 嵌 manifest/图标 → 复制到根 → 自检
.\build-rs.ps1 -SkipTest                      # 同上，跳过自检（只改文档时用）
cd rs; cargo test -j 4                        # 41 个单元测试 + 2 个快照测试
cd rs; cargo build --release -j 4
.\轰炸.exe --gui                               # 开面板（不带参数双击也会开）
.\轰炸.exe --self-test                         # 46 项，不碰键鼠
pwsh -File tools\make-icon.ps1                # 重建 rs\app.ico
pwsh -File tools\package-release.ps1          # 打包 dist\bomb-v3.4.0-win64.zip + SHA256SUMS.txt
```

跑真实发送前先 `--dry-run --preview` 看渲染出来的到底是什么。

**快照（`rs/tests/golden/`）怎么维护**：25 组参数各跑一次
`--dry-run --preview 20 --no-save -y`，与基线逐字节比对（含退出码）。
确认输出变化是有意的之后重新采集：

```powershell
cd rs; $env:BOMB_GOLDEN_BLESS="1"; cargo test --test golden; Remove-Item Env:BOMB_GOLDEN_BLESS
```

然后 review `git diff rs/tests/golden/`。**不要为了让测试变绿而重采基线。**

## 不明显的约束

- **不引 `windows` crate**。`w32/ffi.rs` 里手写 `extern "system"` 声明，
  连面板控件（`gui/ffi_gui.rs`）也一样。crate 版本间签名漂移大，而这里用不到它的封装。
- **`GetConsoleWindow` 在 kernel32，不在 user32**。挂错 DLL 会直接找不到符号。
- **`OpenClipboard` 必须传真实 HWND**。传 NULL 后 `EmptyClipboard` 会把 owner 置空，
  按文档接下来的 `SetClipboardData` 直接失败（踩过）。
- **`SendInput` 被 UIPI 挡下时不报错、返回值也正常**，只是什么都没发生。
  所以有完整性级别预检（`integrity_level` / `self_integrity`），目标更高就明确报错。
- **微信 4.x 主窗口标题只有「微信」，不含会话名**。标题校验只在独立聊天窗
  （类名 `mmui::ChatSingleWindow`）上成立；`is_main_window()` 负责识别盲发场景。
- **粘贴前要清空输入框**（`Ctrl+A` + `Delete` 两遍），否则上一轮残留或用户草稿会被拼进来。
- **相对路径解析基准**：相对**程序所在目录**解析 `--pool` / `--batch` / 配置 / 日志。
  集成测试用 `BOMB_APP_DIR` 覆盖它（`config::app_dir`）。
- **`expand_weights` 全 0 返回空列表**，`build_messages` 必须提前返回：
  否则 `blocks[i % len(blocks)]` 会 panic（Python 版当年就是在这里除零）。
- **日志默认只写文件**，`-v` 才同时打到 stderr。多一行 stderr 会让快照对不上。
- **面板是手写 Win32 控件，不引 GUI crate**（`rs/src/gui/`）。系统控件几乎不增体积，
  代价是布局要按 96 dpi 手算再乘 `dpi/96`。窗口尺寸也必须跟着放大，
  否则 150% 缩放下右侧被裁（踩过）。
- **面板的工作线程不能摸控件**。进度和日志走 `PostMessageW`（`WM_APP+1/2/3`），
  UI 线程收消息再改控件；`AbortWatcher::set_external_stop` 负责"停止"按钮。
- **`EM_REPLACESEL` 只认 `\r\n`**。日志框里塞单个 `\n` 会被并成一行（踩过）。
- **跨进程改另一个程序的 EDIT 文本不可靠**。`SetWindowText`/`GetWindowText`
  在自动化测试里对面板控件时灵时不灵；验证面板行为要写 `sender_config.json`
  让面板自己填表，别用外部脚本往控件里塞值（panel 自测这么翻过车）。
- **`RegisterHotKey` 对 F12 必然返回 1409**（系统保留给调试器，本机实测）。
  所以中止键保留 `GetAsyncKeyState` 轮询做回落；F10/Esc/Pause 能注册成功，
  注册成功后该键被本进程独占、不再传给聊天窗口。
- **`usage.json` 的落盘条件**：`save_config && !allow_multi && !dry_run`。
  快照测试靠 `--no-save` 保持确定性，改这个条件前先看 `rate::for_config`。
- **clap 帮助文本里别写半个花括号的 `{n}`**：会被 clap 当真、从 `-h` 输出里消失
  （其他占位符如 `{pool}`/`{time}` 反而没事）。用全角 `｛n｝` 或改写措辞。
- **别用"替换函数"的方式驱动真实发送**。子代理曾为了看输出直接跑批量流程，
  把按键打进了当时的前台窗口、覆盖了用户剪贴板。要验证发送路径就用
  `--dry-run`、或在自检里用 `PostThreadMessage` 伪造信号。
- **manifest 与图标是"事后贴上去"的**：`build-rs.ps1` 在 cargo 之后调
  `tools/embed-res.ps1`（kernel32 `UpdateResource`，不需要 mt.exe）。
  cargo 每次重建都会丢掉资源，所以嵌入必须在 copy 之前、每次 build 之后跑。
  没有 manifest 时 comctl32 退回 v5，按钮/进度条就是 Win95 样子（规划候选 8 的根因）。
- **`NONCLIENTMETRICSW` 是 504 字节，`iPaddedBorderWidth` 在末尾**。少了它才是 500
  字节的 XP 尺寸；`SystemParametersInfoForDpi` 的 `uiParam` 必须传 `cbSize`。
  字体用 `CreateFontIndirectW(&lfMessageFont)`，不要写死"微软雅黑 9pt"。
- **`LVITEMW` 在 x64 上是 88 字节，不是 96**：`iImage`(36) 之后 `lParam` 只需 8 字节
  对齐，pad 到 40 而不是 48。`LVCOLUMNW` 56。`ffi_gui.rs` 里有编译期断言钉住。
- **短窗冷却返回 `Verdict::Cool`，不是错误**。发送循环遇到 Cool 要睡完继续（可中止），
  遇到 `Halt`（小时/24 小时/会话配额）才结束整轮。混成一种返回值会让默认配置
  发到第 7 条就整轮停掉。冷却时窗口被清空（`cooldown_until` 同时充当窗口起点），
  否则冷却结束会立刻再次触发。
- **面板的批量事件走队列 + `WM_BATCH`**：工作线程只往 `Arc<Mutex<Vec<Event>>>` 里推、
  再 `PostMessage`，ListView 的 `LVM_SETITEMTEXTW` 只在 UI 线程里调。
- **`batch` 字段会写进配置**（面板上填的列表路径下次还在）；`per_contact` / `state` /
  `resume` 仍然只对本次运行有效。
- **系统色当刷子必须 +1**：`COLOR_BTNFACE as HBRUSH` 是无效句柄，窗口背景擦除会失败，
  而 STATIC 默认按 `COLOR_BTNFACE` 自绘——v3.3 截图里那些"灰底假输入框"就是这么来的。
  现在统一走 `theme::bg()` + `WM_ERASEBKGND` + `WM_CTLCOLORSTATIC`。
- **深色模式靠 uxtheme 未公开序号**：`SetPreferredAppMode`(135) 设进程模式，
  `AllowDarkModeForWindow`(133) 每个控件单独放行；少了 133，`DarkMode_Explorer`
  对 ListView/表头不生效。进度条和列表还要先 `SetWindowTheme(hwnd, L" ", L" ")`
  摘掉视觉样式，`PBM_*COLOR` / `LVM_*COLOR` 才认。
- **`LVM_SETBKCOLOR` 是 `LVM_FIRST + 1`**（`+0` 是 GET）；写错不报错、只是没效果。
- **关闭窗口 = 收进托盘**（双击托盘恢复，右键菜单退出）。设 `BOMB_NO_TRAY=1`
  时退回"关闭即退出"，截图和自动化用这个。
- **`ui_state.json` 与 `sender_config.json` 分开**：窗口位置、深色开关、批量区折叠
  不是发送参数，清配置时不该丢，也不受 `--no-save` 影响。
- **日志文件首次写入才创建**，启动时清 7 天前的 `send_*.log`：空跑不再留空文件。
- **`gui/` 拆成 `mod.rs`（状态/事件）+ `layout.rs`（控件与布局）+ `theme.rs` +
  `tray.rs` + `uistate.rs`**。子模块用 `use super::*` 拿父模块私有项。
- **静态链接 CRT**（`rs/.cargo/config.toml` 的 `+crt-static`）：发布 exe 不再依赖
  `VCRUNTIME140.dll`。验证办法是搜 PE 里有没有这个字符串，不是看本机能不能跑。
- **VERSIONINFO 由 `tools/embed-res.ps1` 现算**（`-Version` 从 `rs/Cargo.toml` 读）：
  `0xFEEF04BD` 在 PowerShell 里是负的 int32，要用 `[uint32]::Parse(..., HexNumber)`。
- **单实例锁在 GUI 分支之前**：面板双开会让两份实例抢键盘、`usage.json` 后写覆盖前写。
  抢不到锁时面板模式会叫醒已有窗口，而不是静默退出。

## 人类裁决

- **2026-12-09：核心改用 Rust**（`~/.dsh/AGENTS.md` 的编程语言一节）。
  范围：注入层、窗口识别、配置、模板、护栏、发送核心、批量、CLI、面板。
- **2026-12-09：删除 Python 参考实现**。Rust 版补齐面板与前置检查后功能对齐，
  Python 版只保留在 git 历史里；行为基准改成 `rs/tests/golden/` 快照。
- **2026-12-09：默认节奏 3.0 秒 ±1.0**，低于 2.5 秒时警告。依据见 `docs/风控调研.md`。
  **速率护栏默认开启**（60/时、200/24时、30/时/会话，滚动窗口，跨运行累加），
  要关是 `--no-limits`。
- **2026-12-09：双击默认开图形面板**。`--gui` 强行开面板，带参数则走命令行。
- **2026-12-09：面板视觉重做进规划**（候选 8）。用户点名"太丑"，先做
  manifest + 图标 + 系统字体三步里的第一步，不引 GUI 框架。
- **2026-12-09：产物改名 `轰炸.exe`**（原 `轰炸-rs.exe`，后缀只为区分已删除的 Python 版）。
- **2026-12-09：短窗限流模型采纳并默认开启**（候选 6）。120 秒内 6 条 → 30–75 秒冷却，
  冷却结束自动继续（可中止）；新增 `--preset natural|calm|fast|off`，
  `--no-short-window` 单独关，`--no-limits` 仍然全关。依据见 `docs/风控调研.md` 的 B 组。
  这一条把此前"未采纳、待用户决定"的状态改成已裁决。
- **2026-12-09：面板视觉第 1、2 步一起做完**（候选 8）：manifest + 图标 + 系统字体，
  外加分组框/主次按钮/等宽日志/重排布局；第 3 步（深色模式）仍可选、未做。
- **2026-12-09：批量模式进面板**（候选 5）：列表逐人显示状态、默认续跑、
  失败可"重试失败"。
- **2026-12-12：v3.4 一次做完 16 项**：面板体验（P1/P3/P4/S2）、CLI 分组与开关合并
  （P5/S1/S3）、深色模式（P2）、发送核心可测性（F1）、能力三件套（F2/F3/F4）、
  gui 拆分（S4）、工程收口（E1/E2/E3）。
- **2026-12-12：深色默认跟随系统**，手动切换后记住（`ui_state.json` 的 `dark_manual`）。
- **2026-12-12：关闭窗口改为最小化到托盘**，真正退出走托盘右键菜单。
- **2026-12-12：`--no-limits` / `--no-short-window` 转为隐藏别名**：仍然可用，
  只是不再占 `-h` 屏幕；主口径是 `--preset` 与 `--max-*`。
- **2026-12-12：发送核心抽 `Platform` trait**，测试注入假后端，
  补回 v3.2 丢掉的 `send_one` 分支用例（现 41 个单元测试）。
- **2026-12-12：发布工程补齐**：许可证选 **MIT**；静态链接 CRT（不要求 VC++ 运行库）；
  exe 嵌 VERSIONINFO；单实例锁覆盖面板；发布包用 ASCII 文件名
  `bomb-v3.4.0-win64.zip` + `SHA256SUMS.txt`，zip 内保留中文目录名。

## 按需阅读

- `docs/规划.md` —— 目标、已完成项、后续候选与验收标准。动手前先看这里对齐本轮任务。
- `docs/风控调研.md` —— 微信/QQ 风控的公开证据分级，默认值的来源。
- `docs/技术调研.md` —— Windows 输入注入/UIPI/剪贴板/面板/打包的结论与出处。
- `README.md` / `CHANGELOG.md` / `LICENSE` —— 对外发布用；改版本号时三处一起对。

## 安全边界

工具的用途由使用者负责。代码里保留的护栏不是为了免责，是因为它们对应真实的失败：

| 护栏 | 防的是哪个真实失败 |
|---|---|
| `--target` 进程白名单 | 切错程序，整段内容打进了别的窗口 |
| `--title-contains` + `is_main_window` | 在微信内部切错会话，发给了错误的人 |
| 焦点归属检查 | 焦点跑到别的程序，内容打进那个窗口而不是聊天框 |
| 粘贴前 `Ctrl+A`+`Delete` | 上一轮残留/用户草稿被拼进去一起发 |
| 粘贴前回读剪贴板 | 剪贴板管理器改写内容，粘出来是别人的东西 |
| 剪贴板快照/恢复 | 跑完用户的剪贴板被永久覆盖 |
| 单实例锁 | 双击两次，两份实例抢键盘双发 |
| 速率护栏 + 跨运行计数 | 触发平台风控，账号被限制 |
| `SendInput` 后松开修饰键 | 中止后 Ctrl 卡住，污染用户后续输入 |
