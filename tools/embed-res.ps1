# 把 manifest 与图标嵌进已编译好的 exe（不依赖 Windows SDK 的 mt.exe）。
#
# 走 kernel32 的 BeginUpdateResource/UpdateResource/EndUpdateResource：
#   RT_MANIFEST (24), id 1     —— Common-Controls 6 + DPI 感知
#   RT_ICON     (3),  id 1..n  —— 每个尺寸一帧
#   RT_GROUP_ICON (14), id 1   —— 用这些帧组成一个图标
#
# 语言一律 1033：资源查找会先匹配，再回落到中性 0，比只写 0 稳。
# 注意：exe 被签名过时 UpdateResource 会失败（先去掉签名）；exe 正在运行时也会失败。
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Manifest,
    [string]$Icon,
    [string]$Version
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Exe)) { throw "找不到 exe：$Exe" }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class ResUpd {
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr BeginUpdateResource(string pFileName, bool bDeleteExistingResources);

    [DllImport("kernel32", SetLastError = true)]
    public static extern bool UpdateResource(IntPtr hUpdate, IntPtr lpType, IntPtr lpName,
                                             ushort wLanguage, byte[] lpData, uint cbData);

    [DllImport("kernel32", SetLastError = true)]
    public static extern bool EndUpdateResource(IntPtr hUpdate, bool fDiscard);
}
'@

# ---- VS_VERSIONINFO 生成（RT_VERSION） ----
# 结构见 MSDN "VS_VERSIONINFO"：每个节点 WORD 对齐、长度含自身头部，
# 字符串节点的 wValueLength 以 WCHAR 计（含结尾 0）。
function Write-Align([IO.MemoryStream]$ms) {
    while (($ms.Length % 4) -ne 0) { $ms.WriteByte(0) }
}

function Write-Utf16Z([IO.BinaryWriter]$bw, [string]$text) {
    foreach ($ch in $text.ToCharArray()) { $bw.Write([uint16][int][char]$ch) }
    $bw.Write([uint16]0)
}

function New-VsNode {
    param(
        [string]$Key,
        [uint16]$ValueLength,
        [uint16]$Type,
        [byte[]]$Value,
        [System.Collections.Generic.List[byte[]]]$Children
    )
    $ms = New-Object IO.MemoryStream
    $bw = New-Object IO.BinaryWriter($ms)
    $bw.Write([uint16]0)
    $bw.Write($ValueLength)
    $bw.Write($Type)
    Write-Utf16Z $bw $Key
    Write-Align $ms
    if ($null -ne $Value -and $Value.Length -gt 0) { $bw.Write($Value) }
    Write-Align $ms
    if ($null -ne $Children) {
        foreach ($c in $Children) {
            $bw.Write($c)
            Write-Align $ms
        }
    }
    $len = [uint16]$ms.Length
    $bw.Seek(0, [IO.SeekOrigin]::Begin) | Out-Null
    $bw.Write($len)
    $bw.Flush()
    $bytes = $ms.ToArray()
    $bw.Dispose()
    $ms.Dispose()
    Write-Output -NoEnumerate $bytes
}

function New-VsString([string]$Key, [string]$Value) {
    $raw = [Text.Encoding]::Unicode.GetBytes($Value + [char]0)
    New-VsNode -Key $Key -ValueLength ([uint16]($Value.Length + 1)) -Type 1 -Value $raw -Children $null
}

function New-VersionBlob([string]$VersionText) {
    $parts = @($VersionText.Split('.') + @('0', '0', '0', '0'))[0..3]
    $n = @()
    foreach ($x in $parts) { $n += [uint32]$x }
    $msVer = [uint32](($n[0] -shl 16) -bor $n[1])
    $lsVer = [uint32](($n[2] -shl 16) -bor $n[3])

    $ffi = New-Object IO.MemoryStream
    $fw = New-Object IO.BinaryWriter($ffi)
    $sig = [uint32]::Parse('FEEF04BD', [Globalization.NumberStyles]::HexNumber)
    foreach ($d in @(
            $sig, [uint32]0x00010000,
            [uint32]$msVer, [uint32]$lsVer, [uint32]$msVer, [uint32]$lsVer,
            [uint32]0x0000003F, [uint32]0, [uint32]0x00040004,
            [uint32]1, [uint32]0, [uint32]0, [uint32]0)) { $fw.Write($d) }
    $ffiBytes = $ffi.ToArray()
    $fw.Dispose(); $ffi.Dispose()

    $strings = New-Object 'System.Collections.Generic.List[byte[]]'
    $strings.Add((New-VsString 'CompanyName' 'YG'))
    $strings.Add((New-VsString 'FileDescription' '轰炸 —— 前台窗口自动发送器'))
    $strings.Add((New-VsString 'FileVersion' $VersionText))
    $strings.Add((New-VsString 'InternalName' 'bomb'))
    $strings.Add((New-VsString 'LegalCopyright' 'Copyright (c) 2026 YG'))
    $strings.Add((New-VsString 'OriginalFilename' '轰炸.exe'))
    $strings.Add((New-VsString 'ProductName' '轰炸'))
    $strings.Add((New-VsString 'ProductVersion' $VersionText))
    $table = New-VsNode -Key '040904B0' -ValueLength 0 -Type 1 -Value $null -Children $strings
    $sfiKids = New-Object 'System.Collections.Generic.List[byte[]]'
    $sfiKids.Add($table)
    $sfi = New-VsNode -Key 'StringFileInfo' -ValueLength 0 -Type 1 -Value $null -Children $sfiKids

    $tm = New-Object IO.MemoryStream
    $tw = New-Object IO.BinaryWriter($tm)
    $tw.Write([uint32]0x0409); $tw.Write([uint32]0x04B0)
    $tb = $tm.ToArray(); $tw.Dispose(); $tm.Dispose()
    $var = New-VsNode -Key 'Translation' -ValueLength 4 -Type 0 -Value $tb -Children $null
    $vfiKids = New-Object 'System.Collections.Generic.List[byte[]]'
    $vfiKids.Add($var)
    $vfi = New-VsNode -Key 'VarFileInfo' -ValueLength 0 -Type 1 -Value $null -Children $vfiKids

    $top = New-Object 'System.Collections.Generic.List[byte[]]'
    $top.Add($sfi)
    $top.Add($vfi)
    New-VsNode -Key 'VS_VERSION_INFO' -ValueLength 52 -Type 0 -Value $ffiBytes -Children $top
}

# 资源类型（PowerShell 没有 const 声明，用只读变量；类型直接用 IntPtr）
$RT_ICON = [IntPtr]3
$RT_GROUP_ICON = [IntPtr]14
$RT_VERSION = [IntPtr]16
$RT_MANIFEST = [IntPtr]24
$lang = [uint16]1033

$h = [ResUpd]::BeginUpdateResource($Exe, $false)
if ($h -eq [IntPtr]::Zero) {
    throw ("BeginUpdateResource 失败，Win32 错误 {0}（exe 被占用或只读？）" -f [Runtime.InteropServices.Marshal]::GetLastWin32Error())
}

$ok = $true
try {
    if ($Manifest) {
        if (-not (Test-Path $Manifest)) { throw "找不到 manifest：$Manifest" }
        $mb = [IO.File]::ReadAllBytes($Manifest)
        $ok = $ok -and [ResUpd]::UpdateResource($h, $RT_MANIFEST, [IntPtr]1, $lang, $mb, [uint32]$mb.Length)
        if (-not $ok) { throw ("写 manifest 失败，Win32 错误 {0}" -f [Runtime.InteropServices.Marshal]::GetLastWin32Error()) }
        Write-Host ("  · manifest {0} 字节" -f $mb.Length)
    }

    if ($Icon) {
        if (-not (Test-Path $Icon)) { throw "找不到图标：$Icon" }
        $b = [IO.File]::ReadAllBytes($Icon)
        if ($b.Length -lt 6 -or [BitConverter]::ToUInt16($b, 2) -ne 1) { throw "不是 .ico 文件：$Icon" }
        $count = [BitConverter]::ToUInt16($b, 4)
        $group = New-Object System.IO.MemoryStream
        $gw = New-Object System.IO.BinaryWriter($group)
        $gw.Write([uint16]0); $gw.Write([uint16]1); $gw.Write([uint16]$count)

        for ($i = 0; $i -lt $count; $i++) {
            $e = 6 + 16 * $i
            $w = $b[$e]
            $hgt = $b[$e + 1]
            $planes = [BitConverter]::ToUInt16($b, $e + 4)
            $bits = [BitConverter]::ToUInt16($b, $e + 6)
            $size = [BitConverter]::ToUInt32($b, $e + 8)
            $off = [BitConverter]::ToUInt32($b, $e + 12)
            # 帧 id 从 100 起：避开 1（manifest）与其它可能存在的低 id 资源
            $id = 100 + $i
            $data = New-Object byte[] $size
            [Array]::Copy($b, $off, $data, 0, $size)
            if (-not [ResUpd]::UpdateResource($h, $RT_ICON, [IntPtr]$id, $lang, $data, [uint32]$size)) {
                throw ("写 RT_ICON #{0} 失败，Win32 错误 {1}" -f $id, [Runtime.InteropServices.Marshal]::GetLastWin32Error())
            }
            $gw.Write([byte]$w); $gw.Write([byte]$hgt); $gw.Write([byte]0); $gw.Write([byte]0)
            $gw.Write([uint16]$planes); $gw.Write([uint16]$bits)
            $gw.Write([uint32]$size); $gw.Write([uint16]$id)
        }
        $gw.Flush()
        $gb = $group.ToArray()
        $gw.Dispose(); $group.Dispose()
        if (-not [ResUpd]::UpdateResource($h, $RT_GROUP_ICON, [IntPtr]1, $lang, $gb, [uint32]$gb.Length)) {
            throw ("写 RT_GROUP_ICON 失败，Win32 错误 {0}" -f [Runtime.InteropServices.Marshal]::GetLastWin32Error())
        }
        Write-Host ("  · 图标 {0} 帧（group {1} 字节）" -f $count, $gb.Length)
    }

    if ($Version) {
        $vi = New-VersionBlob $Version
        if (-not [ResUpd]::UpdateResource($h, $RT_VERSION, [IntPtr]1, $lang, $vi, [uint32]$vi.Length)) {
            throw ("写 RT_VERSION 失败，Win32 错误 {0}" -f [Runtime.InteropServices.Marshal]::GetLastWin32Error())
        }
        Write-Host ("  · 版本信息 {0}" -f $Version)
    }
} catch {
    $ok = $false
    $err = $_
    [void][ResUpd]::EndUpdateResource($h, $true)   # 丢弃，别留半套资源
    throw $err
} finally {
    if ($ok) {
        if (-not [ResUpd]::EndUpdateResource($h, $false)) {
            throw ("EndUpdateResource 提交失败，Win32 错误 {0}" -f [Runtime.InteropServices.Marshal]::GetLastWin32Error())
        }
    }
}

Write-Host "  资源已写入 $Exe"
