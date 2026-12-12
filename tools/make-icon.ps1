# 生成 rs/app.ico：深蓝圆角底 + 白色三连箭头（批量发送的语义）。
# 每个尺寸单独绘制，避免从 256 缩到 16 时笔画糊掉。
# 用法：pwsh -File tools\make-icon.ps1 [-Out rs\app.ico]
param(
    [string]$Out = (Join-Path (Split-Path -Parent $PSScriptRoot) 'rs\app.ico')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-IconPng {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    # 圆角底：半径按比例，小尺寸下留一点点边距
    $pad = [math]::Max(0, [math]::Round($Size * 0.02))
    $r = [math]::Max(2, [math]::Round($Size * 0.22))
    $rect = New-Object System.Drawing.RectangleF($pad, $pad, ($Size - 2 * $pad), ($Size - 2 * $pad))
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $path.AddArc($rect.X, $rect.Y, $d, $d, 180, 90)
    $path.AddArc($rect.Right - $d, $rect.Y, $d, $d, 270, 90)
    $path.AddArc($rect.Right - $d, $rect.Bottom - $d, $d, $d, 0, 90)
    $path.AddArc($rect.X, $rect.Bottom - $d, $d, $d, 90, 90)
    $path.CloseFigure()

    $c1 = [System.Drawing.Color]::FromArgb(255, 37, 99, 235)   # #2563EB
    $c2 = [System.Drawing.Color]::FromArgb(255, 30, 64, 175)   # #1E40AF
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, $c1, $c2, 90.0)
    $g.FillPath($brush, $path)

    # 三连右箭头：位置与粗细都按尺寸走
    $unit = $Size / 256.0
    $penW = [math]::Max(1.0, 26.0 * $unit)
    $pen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, $penW)
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round

    $xs = @(66.0, 118.0, 170.0)
    $alpha = @(110, 190, 255)
    for ($i = 0; $i -lt $xs.Count; $i++) {
        $col = [System.Drawing.Color]::FromArgb($alpha[$i], 255, 255, 255)
        $pen.Color = $col
        $x = $xs[$i] * $unit
        $top = 74.0 * $unit
        $bottom = 182.0 * $unit
        $mid = 128.0 * $unit
        $tip = $x + 44.0 * $unit
        $g.DrawLine($pen, $x, $top, $tip, $mid)
        $g.DrawLine($pen, $tip, $mid, $x, $bottom)
    }

    $pen.Dispose()
    $brush.Dispose()
    $path.Dispose()
    $g.Dispose()

    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $bytes = $ms.ToArray()
    $ms.Dispose()
    return , $bytes
}

$sizes = @(16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
$frames = @()
foreach ($s in $sizes) { $frames += , (New-IconPng -Size $s) }

$outDir = Split-Path -Parent $Out
if (-not (Test-Path $outDir)) { New-Item -ItemType Directory -Path $outDir | Out-Null }

$fs = [System.IO.File]::Create($Out)
$bw = New-Object System.IO.BinaryWriter($fs)
try {
    $bw.Write([uint16]0)              # reserved
    $bw.Write([uint16]1)              # type = icon
    $bw.Write([uint16]$sizes.Count)   # count
    $offset = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $s = $sizes[$i]
        $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))  # width
        $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))  # height
        $bw.Write([byte]0)            # color count
        $bw.Write([byte]0)            # reserved
        $bw.Write([uint16]1)          # planes
        $bw.Write([uint16]32)         # bit count
        $bw.Write([uint32]$frames[$i].Length)
        $bw.Write([uint32]$offset)
        $offset += $frames[$i].Length
    }
    foreach ($f in $frames) { $bw.Write($f) }
} finally {
    $bw.Flush()
    $bw.Dispose()
    $fs.Dispose()
}

$len = (Get-Item $Out).Length
Write-Host ("图标已生成：{0}（{1} 个尺寸，{2} 字节）" -f $Out, $sizes.Count, $len)
