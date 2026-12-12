# 打一个可直接分发的 zip：exe + 说明 + 示例 + 许可证，并给出 SHA-256。
#
# 用法：先 .\build-rs.ps1，再 pwsh -File tools\package-release.ps1
param(
    [string]$Version
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

if (-not $Version) {
    $line = Select-String -Path (Join-Path $root 'rs\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw '读不到 rs\Cargo.toml 的 version' }
    $Version = $line.Matches[0].Groups[1].Value
}

$exe = Join-Path $root '轰炸.exe'
if (-not (Test-Path $exe)) { throw "没有 $exe，先跑 .\build-rs.ps1" }

$name = "轰炸-v$Version-win64"
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

$files = @(
    @{ From = $exe; To = '轰炸.exe' },
    @{ From = (Join-Path $root '使用说明.txt'); To = '使用说明.txt' },
    @{ From = (Join-Path $root 'README.md'); To = 'README.md' },
    @{ From = (Join-Path $root 'CHANGELOG.md'); To = 'CHANGELOG.md' },
    @{ From = (Join-Path $root 'LICENSE'); To = 'LICENSE' },
    @{ From = (Join-Path $root '示例-联系人.txt'); To = '示例-联系人.txt' },
    @{ From = (Join-Path $root '示例-词库.txt'); To = '示例-词库.txt' },
    @{ From = (Join-Path $root '示例-词库-a.txt'); To = '示例-词库-a.txt' }
)
foreach ($f in $files) {
    if (-not (Test-Path $f.From)) { throw "缺文件：$($f.From)" }
    Copy-Item $f.From (Join-Path $stage $f.To) -Force
}

$zip = Join-Path $dist "bomb-v$Version-win64.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal

$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
$sum = Join-Path $dist 'SHA256SUMS.txt'
"$hash  bomb-v$Version-win64.zip" | Set-Content -Path $sum -Encoding ascii

Write-Host ("打包完成：{0}" -f $zip)
Write-Host ("SHA-256：{0}" -f $hash)
Write-Host ("校验文件：{0}" -f $sum)
