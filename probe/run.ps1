$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System;using System.Runtime.InteropServices;
public class N{[DllImport("shell32.dll",CharSet=CharSet.Unicode)]public static extern void SHChangeNotify(int e,uint f,string a,IntPtr b);
[DllImport("shell32.dll")]public static extern void SHChangeNotify(int e,uint f,IntPtr a,IntPtr b);
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();}
'@
[N]::SetProcessDPIAware() | Out-Null
$d = 'C:\probe'; New-Item -ItemType Directory -Force $d | Out-Null
$rgb = @{ red = @(255,0,0); green = @(0,255,0); blue = @(0,0,255); magenta = @(255,0,255) }
foreach ($k in $rgb.Keys) {
  $b = New-Object Drawing.Bitmap 32,32
  $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb($rgb[$k][0],$rgb[$k][1],$rgb[$k][2])); $g.Dispose()
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); $png = $m.ToArray()
  $o = New-Object IO.BinaryWriter ([IO.File]::Create("$d\$k.ico"))
  $o.Write([uint16]0);$o.Write([uint16]1);$o.Write([uint16]1);$o.Write([byte]32);$o.Write([byte]32);$o.Write([uint16]0);$o.Write([uint16]1);$o.Write([uint16]32);$o.Write([uint32]$png.Length);$o.Write([uint32]22);$o.Write($png);$o.Close()
}
$csc = Get-ChildItem C:\Windows\Microsoft.NET\Framework*\v4*\csc.exe | Select-Object -First 1
& $csc.FullName /nologo /target:winexe "/win32icon:$d\red.ico" "/out:$d\Probe.exe" "$PSScriptRoot\app.cs" | Out-Host
$script:out = @()
function Pic($name, $q = 25) {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $p = New-Object Drawing.Bitmap $s.Width, $s.Height
  [Drawing.Graphics]::FromImage($p).CopyFromScreen(0, 0, 0, 0, $p.Size)
  $p = New-Object Drawing.Bitmap $p, 512, 384
  $e = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | ? MimeType -eq 'image/jpeg'
  $a = New-Object Drawing.Imaging.EncoderParameters 1
  $a.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]$q)
  $m = New-Object IO.MemoryStream; $p.Save($m, $e, $a)
  $t = [Convert]::ToBase64String($m.ToArray())
  for ($i = 0; $i -lt 4 -and $i * 4000 -lt $t.Length; $i++) { Write-Host "::notice title=pic-$name-$i::$($t.Substring($i * 4000, [Math]::Min(4000, $t.Length - $i * 4000)))" }
}
function Look($what) {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $h = 70; $p = New-Object Drawing.Bitmap $s.Width, $h
  try { [Drawing.Graphics]::FromImage($p).CopyFromScreen(0, $s.Height - $h, 0, 0, $p.Size) } catch { $script:out += "$what : $_"; return }
  $n = @{}
  for ($y=0;$y -lt $h;$y+=2){for($x=0;$x -lt $s.Width;$x+=2){$c=$p.GetPixel($x,$y);foreach($k in $rgb.Keys){$q=$rgb[$k];if([Math]::Abs($c.R-$q[0])+[Math]::Abs($c.G-$q[1])+[Math]::Abs($c.B-$q[2]) -lt 90){$n[$k]++}}}}
  $script:out += "$what : " + (($n.Keys | Sort-Object | % { "$_=$($n[$_])" }) -join ' ')
}
function Tell($c) { Set-Content "$d\cmd.txt" $c -NoNewline; Start-Sleep -Milliseconds 400 }
function Link($path, $icon) { $l = (New-Object -ComObject WScript.Shell).CreateShortcut($path); $l.TargetPath = "$d\Probe.exe"; $l.IconLocation = "$icon,0"; $l.Save() }
function Item($path) { [N]::SHChangeNotify(0x2000, 0x1005, $path, [IntPtr]::Zero) }
function Assoc { [N]::SHChangeNotify(0x08000000, 0x1000, [IntPtr]::Zero, [IntPtr]::Zero) }
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Probe.lnk"
$pins = "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
$out += "windows $([Environment]::OSVersion.Version) explorer $((Get-Process explorer -ea 0).Count) screen $([Windows.Forms.Screen]::PrimaryScreen.Bounds)"
$o = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE'; New-Item $o -Force | Out-Null; Set-ItemProperty $o DisablePrivacyExperience 1 -Type DWord
$out += 'before: ' + ((Get-Process | ? { $_.SessionId -eq 2 } | % Name | Sort-Object -Unique) -join ',')
Get-Process WWAHost, UserOOBEBroker, CloudExperienceHost*, msedgewebview2 -ea 0 | Stop-Process -Force -ea 0; Start-Sleep 5
Look 'empty'
$a = Start-Process "$d\Probe.exe" -PassThru; Start-Sleep 5; Look 'A no shortcut, start'; Pic 'A'; $out += "csc $(Test-Path $d\Probe.exe) running $(-not $a.HasExited) win $((Get-Process -Id $a.Id -ea 0).MainWindowHandle) session $((Get-Process -Id $PID).SessionId)/$((Get-Process explorer -ea 0).SessionId -join ',')"
Tell "icon|$d\blue.ico"; Start-Sleep 1; Look 'A window blue 1s'; Start-Sleep 4; Look 'A window blue 5s'
Tell "icon|$d\green.ico"; Start-Sleep 1; Look 'A window green 1s'
Stop-Process $a; Start-Sleep 1
Link $menu "$d\red.ico"; Item $menu; Start-Sleep 5
$a = Start-Process $menu -PassThru; Start-Sleep 5; Look 'B menu red, start'
Tell "icon|$d\blue.ico"; Start-Sleep 1; Look 'B window blue 1s'; Start-Sleep 4; Look 'B window blue 5s'
Link $menu "$d\blue.ico"; Item $menu; Start-Sleep 3; Look 'B menu blue 3s'
Tell "icon|$d\green.ico"; Start-Sleep 2; Look 'B window green 2s'
Assoc; Start-Sleep 5; Look 'B assoc 5s'
Get-Process Probe | Stop-Process; Start-Sleep 1
# Pinned
Link $menu "$d\red.ico"; Item $menu
$xml = @"
<?xml version="1.0" encoding="utf-8"?>
<LayoutModificationTemplate xmlns="http://schemas.microsoft.com/Start/2014/LayoutModification" xmlns:defaultlayout="http://schemas.microsoft.com/Start/2014/FullDefaultLayout" xmlns:start="http://schemas.microsoft.com/Start/2014/StartLayout" xmlns:taskbar="http://schemas.microsoft.com/Start/2014/TaskbarLayout" Version="1">
<CustomTaskbarLayoutCollection PinListPlacement="Replace"><defaultlayout:TaskbarLayout><taskbar:TaskbarPinList><taskbar:DesktopApp DesktopApplicationLinkPath="$menu"/></taskbar:TaskbarPinList></defaultlayout:TaskbarLayout></CustomTaskbarLayoutCollection></LayoutModificationTemplate>
"@
Set-Content "$d\layout.xml" $xml -Encoding UTF8
$k = 'HKCU:\Software\Policies\Microsoft\Windows\Explorer'; New-Item $k -Force | Out-Null
Set-ItemProperty $k StartLayoutFile "$d\layout.xml" -Type ExpandString; Set-ItemProperty $k LockedStartLayout 1 -Type DWord
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband' -Recurse -Force -ea 0
Stop-Process -Name explorer -Force; Start-Sleep 15
if (-not (Get-Process explorer -ea 0)) { Start-Process explorer; Start-Sleep 15 }
$out += 'pins: ' + ((Get-ChildItem $pins -ea 0 | % Name) -join ', ')
Look 'C pinned, not running'
$pin = Get-ChildItem $pins -Filter Probe*.lnk -ea 0 | Select-Object -First 1 -ExpandProperty FullName
$a = Start-Process "$d\Probe.exe" -PassThru; Start-Sleep 5; Look 'C start'; Pic 'C'
Tell "icon|$d\blue.ico"; Start-Sleep 3; Look 'C window blue 3s'
if ($pin) {
  Link $pin "$d\blue.ico"; Item $pin; Start-Sleep 3; Look 'C pin blue + updateitem 3s'
  Link $menu "$d\blue.ico"; Item $menu; Start-Sleep 3; Look 'C menu blue + updateitem 3s'
  [N]::SHChangeNotify(0x1000, 0x1005, $pins, [IntPtr]::Zero); Start-Sleep 3; Look 'C updatedir 3s'
  Tell "tab"; Start-Sleep 3; Look 'C tab removed and added'
  Assoc; Start-Sleep 5; Look 'C assoc 5s'
}
Tell "prop|3|$d\magenta.ico,0"; Start-Sleep 3; Look 'D relaunch icon only 3s'
Tell "prop|2|$d\Probe.exe"; Tell "prop|4|Probe"; Tell "prop|5|Probe.App"; Start-Sleep 3; Look 'D with own id 3s'
Tell "prop|3|$d\green.ico,0"; Start-Sleep 3; Look 'D relaunch green 3s'
if (Test-Path "$d\err.txt") { $out += Get-Content "$d\err.txt" -Raw }
$text = ($out -join "`n"); Write-Host $text
$e = $text.Replace('%','%25').Replace("`r",'').Replace("`n",'%0A')
Write-Host "::notice title=probe::$e"
