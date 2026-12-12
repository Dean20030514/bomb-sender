# 编译并复制到项目根为 轰炸.exe（相对路径按 exe 所在目录解析，所以必须放在根）
#
# 编译后把 rs\app.manifest 与 rs\app.ico 嵌进 exe：
#   没有 manifest，comctl32 退回 v5，按钮/进度条是 Win95 外观（规划候选 8 第 1 步）。
#   嵌入走 tools\embed-res.ps1（kernel32 UpdateResource，不依赖 Windows SDK 的 mt.exe）。
# 每次重新编译都会丢资源，所以嵌入必须在 copy 之前、每次 build 之后跑。
param(
    [switch]$SkipTest
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { throw "找不到 cargo：$cargo" }

Push-Location (Join-Path $root 'rs')
try {
    & $cargo build --release -j 4
    if ($LASTEXITCODE -ne 0) { throw 'cargo build 失败' }
} finally {
    Pop-Location
}

$built = Join-Path $root 'rs\target\release\bomb.exe'
if (-not (Test-Path $built)) { throw "没有产出 $built" }

Write-Host '--- 嵌入 manifest、图标与版本信息 ---'
$verLine = Select-String -Path (Join-Path $root 'rs\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $verLine) { throw '读不到 rs\Cargo.toml 的 version' }
$ver = $verLine.Matches[0].Groups[1].Value
& (Join-Path $root 'tools\embed-res.ps1') `
    -Exe $built `
    -Manifest (Join-Path $root 'rs\app.manifest') `
    -Icon (Join-Path $root 'rs\app.ico') `
    -Version $ver

$final = Join-Path $root '轰炸.exe'
Copy-Item $built $final -Force
$mb = [math]::Round((Get-Item $final).Length / 1MB, 2)
Write-Host ("完成：{0}（{1} MB）" -f $final, $mb)

if (-not $SkipTest) {
    Write-Host '--- 自检 ---'
    & $final --self-test
    if ($LASTEXITCODE -ne 0) { throw '自检失败' }
}
