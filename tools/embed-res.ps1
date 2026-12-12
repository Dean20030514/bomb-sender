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
    [string]$Icon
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

# 资源类型（PowerShell 没有 const 声明，用只读变量；类型直接用 IntPtr）
$RT_ICON = [IntPtr]3
$RT_GROUP_ICON = [IntPtr]14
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
