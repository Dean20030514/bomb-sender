# 重新打包 轰炸.exe（GUI 版）/ 轰炸-cli.exe（精简版）/ 目录版
#
# 用法（在 PowerShell 里，或右键「使用 PowerShell 运行」）：
#   .\build.ps1                     只打 GUI 版（默认，含 tkinter 图形面板）
#   .\build.ps1 -Target cli         只打精简版（不含 tkinter，面板自动降级为控制台）
#   .\build.ps1 -Target both        两个都打
#   .\build.ps1 -Target onedir      只打目录形态（启动快、杀软误报少，整目录分发）
#   .\build.ps1 -Entry 别的入口.py    换入口脚本（默认 轰炸.py）
#
# 产物（都在项目根目录）：
#   轰炸.exe        GUI 版，双击开面板
#   轰炸-cli.exe    精简版，只有命令行
#   轰炸-目录版\     目录形态，_internal 一起拷走才跑得起来
#
# 体积说明（2026-12-09 实测，Python 3.15.3 + PyInstaller 6.22.3）：
#   同一份 轰炸.py 打两种形态：GUI 版 14,074,832 B（13.42 MiB）、
#   CLI 版 10,561,535 B（10.07 MiB）。两者差的 3.35 MiB 就是 tkinter + tcl/tk
#   （tcl90.dll 3.3 MB + tcl9tk90.dll 2.1 MB + _tkinter.pyd）。
#   GUI 版解包后 27.7 MB / 69 个文件，大头是 python315.dll 7.5 MB、
#   libcrypto-3.dll 5.8 MB、libssl-3.dll 1.3 MB、tcl/tk 5.5 MB。
#   下面这份排除清单就是冲着 OpenSSL 和几个没人用的标准库扩展去的。
#
# 关于 --optimize 2：官方文档的意思是「运行时的 optimize 标志改不了已收集的字节码，
# 必须在构建时用 --optimize 生效」，不是说它没用。脚本里没有依赖 __doc__ 的地方、
# 也没有 assert，所以 2 级安全，省下的量虽然只有几十 KB，但白拿。
# 关于 --strip：官方文档写明 not recommended for Windows，不用。
# 关于 UPX：保持 --noupx。UPX 壳本身是重点误报特征，省下的一两 MB 不值得。

[CmdletBinding()]
param(
    # 打包目标
    [ValidateSet('gui', 'cli', 'both', 'onedir')]
    [string]$Target = 'gui',

    # 入口脚本，相对项目根目录或绝对路径
    [string]$Entry = '轰炸.py',

    # 失败时不停住窗口（自动化用）
    [switch]$NoPause
)

$ErrorActionPreference = 'Stop'

# 双击 / 右键运行时没有任何参数，出错信息会一闪而过，所以停一下
$interactive = $false
if ($PSBoundParameters.Count -eq 0) { $interactive = $true }
if ($NoPause) { $interactive = $false }

$root = Split-Path -Parent $MyInvocation.MyCommand.Path

function Stop-Build {
    param([string]$Message)
    Write-Host ''
    Write-Host ('打包失败：' + $Message) -ForegroundColor Red
    if ($interactive -and $Host.Name -eq 'ConsoleHost') {
        Read-Host '按回车键退出' | Out-Null
    }
    exit 1
}

function Format-MB {
    param([long]$Bytes)
    return ([string]([math]::Round($Bytes / 1MB, 2)) + ' MB')
}

# ---------------------------------------------------------------- 排除清单
# 分两类：
#   1) 实测在默认参数产物里、但 轰炸.py 运行时从不导入的（省体积的大头）
#   2) 标准库里的大件、脚本没用到（现在多半没被打进去，留着防以后误引）
# 判断依据是 profile 出来的运行时模块闭包 + pyi-archive_viewer 的包内容，
# 细节写在 docs/技术调研.md。csv / uuid / threading / queue / io 是真用到的，
# 不要往这个清单里加。
$commonExcludes = @(
    # 第三方：只在源码模式（非 Windows 分支）用，打包时一个都不要
    'pyautogui',
    'pyperclip',
    'pyscreeze',
    'pymsgbox',
    'mouseinfo',
    'pygetwindow',
    'pytweening',
    'PIL',
    'numpy',
    'cv2',
    'pandas',

    # 最大的一块：hashlib 在 CPython 里走内置 _sha2/_md5，脚本又不用 hashlib，
    # 排掉 _hashlib 就不用带 OpenSSL。连带 libcrypto-3.dll 5.8 MB、
    # libssl-3.dll 1.3 MB、libtommath.dll、zlib1.dll 一起下去
    'hashlib',
    '_hashlib',
    'ssl',
    '_ssl',

    # 下面这几个在默认产物里各自占一块，脚本里一次都没出现
    'unicodedata',      # 0.75 MB
    'decimal',          # 0.33 MB
    '_decimal',
    'lzma',             # 0.17 MB
    '_lzma',
    'bz2',              # 0.09 MB
    '_bz2',
    'compression',      # 3.14+ 的 compression.zstd 走 _zstd.pyd
    '_zstd',            # 0.51 MB
    'select',
    'socket',
    '_socket',

    # 标准库大件
    'sqlite3',
    '_sqlite3',
    'selectors',
    'socketserver',
    'multiprocessing',
    'concurrent',
    'asyncio',
    'email',
    'http',
    'urllib',
    'xml',
    'xmlrpc',
    'html',
    'wsgiref',
    'cgi',
    'cgitb',
    'ftplib',
    'smtplib',
    'imaplib',
    'poplib',
    'telnetlib',
    'nntplib',

    # 打包工具链和开发期的东西
    'unittest',
    'doctest',
    'pydoc',
    'pydoc_data',
    'test',
    'idlelib',
    'turtle',
    'turtledemo',
    'lib2to3',
    'ensurepip',
    'venv',
    'distutils',
    'setuptools',
    'pkg_resources',
    'pip'
)

# 精简版额外排掉 tkinter 全家，面板走「没有 tkinter」的降级分支
$cliExcludes = @(
    'tkinter',
    '_tkinter',
    'tkinter.ttk',
    'tkinter.messagebox',
    'tkinter.filedialog',
    'tkinter.simpledialog',
    'tkinter.scrolledtext'
)

# GUI / 目录版：入口脚本里的 tkinter 是函数内延迟导入，静态分析能识别，
# 这里再显式标一遍当保险，省得以后挪动代码忘了
$guiHiddenImports = @(
    'tkinter',
    'tkinter.ttk',
    'tkinter.messagebox',
    'tkinter.filedialog'
)

# ---------------------------------------------------------------- 找 Python
# 候选顺序与旧版一致：本机已知安装位置 → PATH
$candidates = @(
    "$env:LOCALAPPDATA\Programs\Python\Python315\python.exe",
    "$env:LOCALAPPDATA\Programs\Python\Python314\python.exe",
    "$env:LOCALAPPDATA\Programs\Python\Python313\python.exe",
    "C:\Python315\python.exe"
)
$py = $null
foreach ($c in $candidates) {
    if (Test-Path -LiteralPath $c) {
        $py = $c
        break
    }
}
if (-not $py) {
    $cmd = Get-Command python -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { $py = $cmd.Source }
}
if (-not $py) {
    Stop-Build '找不到 python.exe。请先安装 Python 3.9+，安装时勾选 Add python.exe to PATH'
}
Write-Host ('使用解释器：' + $py)

$pyVersion = ((& $py -c "import sys;print(sys.version.split()[0])" 2>&1) -join ' ').Trim()
if ($LASTEXITCODE -ne 0) {
    Stop-Build ('解释器跑不起来：' + $py + '（' + $pyVersion + '）')
}
Write-Host ('Python 版本：' + $pyVersion)

# ---------------------------------------------------------------- 查 PyInstaller
$piRaw = & $py -m PyInstaller --version 2>&1
if ($LASTEXITCODE -ne 0) {
    Write-Host ''
    Write-Host '当前解释器没有 PyInstaller。先执行这一条，然后重新跑本脚本：' -ForegroundColor Yellow
    Write-Host ('  "' + $py + '" -m pip install --upgrade pyinstaller') -ForegroundColor Yellow
    Write-Host ''
    Write-Host ('原始输出：' + (($piRaw -join ' | ').Trim())) -ForegroundColor DarkGray
    Stop-Build ('PyInstaller 未安装：' + $py)
}
$piVersion = (($piRaw -join ' ').Trim())
Write-Host ('PyInstaller 版本：' + $piVersion)

# --optimize 是 PyInstaller 6.6 才有的，老版本跳过（不影响其它参数）
$supportsOptimize = $false
if ($piVersion -match '^(\d+)\.(\d+)') {
    $piMajor = [int]$Matches[1]
    $piMinor = [int]$Matches[2]
    if ($piMajor -gt 6) {
        $supportsOptimize = $true
    }
    elseif ($piMajor -eq 6 -and $piMinor -ge 6) {
        $supportsOptimize = $true
    }
}
if (-not $supportsOptimize) {
    Write-Host '注意：PyInstaller 低于 6.6，跳过 --optimize 2（升到最新版可以再省一点）' -ForegroundColor Yellow
}

# ---------------------------------------------------------------- 入口脚本
$entryPath = $Entry
if (-not [System.IO.Path]::IsPathRooted($entryPath)) {
    $entryPath = Join-Path $root $Entry
}
if (-not (Test-Path -LiteralPath $entryPath)) {
    Stop-Build ('入口脚本不存在：' + $entryPath)
}
Write-Host ('入口脚本：' + $entryPath)

# GUI / 目录版要靠 tkinter 开面板；解释器没装 tkinter 时先提醒（构建不拦）
if ($Target -eq 'gui' -or $Target -eq 'both' -or $Target -eq 'onedir') {
    & $py -c "import tkinter" 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) {
        Write-Host '注意：这个解释器没有可用的 tkinter，面板版双击会降级成控制台问答' -ForegroundColor Yellow
    }
}

# ---------------------------------------------------------------- 打包
$results = @()

function Invoke-OneBuild {
    param(
        [string]$Kind,          # gui / cli / onedir
        [string]$BuildName,     # PyInstaller --name，保持 ASCII
        [string]$OutName,       # 项目根目录里的成品名
        [string]$Label
    )

    $distPath = Join-Path $root ('dist\' + $BuildName)
    $workPath = Join-Path $root ('.build\' + $BuildName)
    $outPath = Join-Path $root $OutName

    $piArgs = @(
        '--noconfirm', '--clean', '--console', '--noupx',
        '--name', $BuildName,
        '--distpath', $distPath,
        '--workpath', $workPath,
        '--specpath', $workPath
    )
    if ($Kind -eq 'onedir') {
        $piArgs += '--onedir'
    }
    else {
        $piArgs += '--onefile'
    }

    # 去掉 docstring 和 assert；脚本里没有依赖 __doc__ 的地方，安全
    if ($supportsOptimize) {
        $piArgs += @('--optimize', '2')
    }

    foreach ($m in $commonExcludes) {
        $piArgs += @('--exclude-module', $m)
    }
    if ($Kind -eq 'cli') {
        foreach ($m in $cliExcludes) {
            $piArgs += @('--exclude-module', $m)
        }
    }
    else {
        foreach ($m in $guiHiddenImports) {
            $piArgs += @('--hidden-import', $m)
        }
    }
    $piArgs += $entryPath

    $before = 0
    if (Test-Path -LiteralPath $outPath) {
        $before = (Get-Item -LiteralPath $outPath).Length
    }

    Write-Host ''
    Write-Host ('==== 打包 ' + $Label + ' → ' + $OutName) -ForegroundColor Cyan
    if ($Kind -eq 'cli') {
        Write-Host '     不含 tkinter，面板会降级成控制台问答' -ForegroundColor DarkGray
    }
    elseif ($Kind -eq 'onedir') {
        Write-Host '     目录形态：启动快、杀软误报少，但要整目录一起分发' -ForegroundColor DarkGray
    }
    else {
        Write-Host '     含 tkinter + tcl/tk（实测多 3.3 MiB），双击可以直接开面板' -ForegroundColor DarkGray
    }

    & $py -m PyInstaller @piArgs
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        Stop-Build ($OutName + ' 打包失败，PyInstaller 退出码 ' + $code)
    }

    $built = Join-Path $distPath ($BuildName + '.exe')
    if (-not (Test-Path -LiteralPath $built)) {
        Stop-Build ('PyInstaller 返回成功，但没有生成 ' + $built)
    }

    $final = $outPath
    if ($Kind -eq 'onedir') {
        # 目录形态要把 _internal 一起带走，只拷 exe 是跑不起来的
        $outDir = Join-Path $root ([System.IO.Path]::GetFileNameWithoutExtension($OutName) + '-目录版')
        if (Test-Path -LiteralPath $outDir) {
            Remove-Item -LiteralPath $outDir -Recurse -Force
        }
        Copy-Item -LiteralPath $distPath -Destination $outDir -Recurse -Force
        $final = Join-Path $outDir ($BuildName + '.exe')
        if (-not (Test-Path -LiteralPath $final)) {
            Stop-Build ('复制之后找不到 ' + $final)
        }
        # 目录内 exe 改名不影响运行（它按自己所在目录找 _internal）
        $renamed = Join-Path $outDir ('轰炸.exe')
        if ($final -ne $renamed) {
            Move-Item -LiteralPath $final -Destination $renamed -Force
            $final = $renamed
        }
        $size = 0
        foreach ($f in (Get-ChildItem -LiteralPath $outDir -Recurse -File -Force)) {
            $size = $size + $f.Length
        }
    }
    else {
        Copy-Item -LiteralPath $built -Destination $outPath -Force
        if (-not (Test-Path -LiteralPath $outPath)) {
            Stop-Build ('复制之后找不到 ' + $outPath)
        }
        $size = (Get-Item -LiteralPath $outPath).Length
        $final = $outPath
    }

    if ($size -le 0) {
        Stop-Build ($final + ' 是 0 字节')
    }

    Write-Host ('完成：' + $final + '  ' + (Format-MB $size)) -ForegroundColor Green
    $script:results += New-Object psobject -Property @{
        Name  = $OutName
        Path  = $final
        Bytes = [long]$size
        Was   = [long]$before
        Label = $Label
    }
}

if ($Target -eq 'gui' -or $Target -eq 'both') {
    Invoke-OneBuild -Kind 'gui' -BuildName 'auto-sender' -OutName '轰炸.exe' -Label 'GUI 版'
}
if ($Target -eq 'cli' -or $Target -eq 'both') {
    Invoke-OneBuild -Kind 'cli' -BuildName 'auto-sender-cli' -OutName '轰炸-cli.exe' -Label 'CLI 精简版'
}
if ($Target -eq 'onedir') {
    Invoke-OneBuild -Kind 'onedir' -BuildName 'auto-sender-dir' -OutName '轰炸-目录版.exe' -Label '目录版'
}

# ---------------------------------------------------------------- 汇总
Write-Host ''
Write-Host '==== 结果' -ForegroundColor Cyan
foreach ($r in $results) {
    Write-Host ('  ' + $r.Name.PadRight(16) + (Format-MB $r.Bytes).PadLeft(9) + '   ' + $r.Label)
    if ($r.Was -gt 0) {
        $deltaMB = ($r.Bytes - $r.Was) / 1MB
        $deltaText = '{0:+0.00;-0.00;0.00}' -f $deltaMB
        Write-Host ('  ' + (' ' * 16) + '旧版 ' + (Format-MB $r.Was) + '，变化 ' + $deltaText + ' MB') -ForegroundColor DarkGray
    }
}

if ($results.Count -eq 0) {
    Stop-Build '没有任何产物'
}

Write-Host ''
Write-Host '自查：' -ForegroundColor Cyan
Write-Host ('  & "' + (Join-Path $root '轰炸.exe') + '" --self-test')
Write-Host '  被杀软拦下时改用 .\build.ps1 -Target onedir。'
Write-Host ''
Write-Host '全部完成。' -ForegroundColor Green
exit 0
