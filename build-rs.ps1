# 编译 Rust 版并复制到项目根（与 Python 版同目录，相对路径行为才一致）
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
$final = Join-Path $root '轰炸-rs.exe'
Copy-Item $built $final -Force
$mb = [math]::Round((Get-Item $final).Length / 1MB, 2)
Write-Host ("完成：{0}（{1} MB）" -f $final, $mb)

if (-not $SkipTest) {
    Write-Host '--- 自检 ---'
    & $final --self-test
    if ($LASTEXITCODE -ne 0) { throw '自检失败' }
}
