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
function Soft($path) { [N]::SHChangeNotify(0x2000, 5, $path, [IntPtr]::Zero) }
$desk = "$([Environment]::GetFolderPath('Desktop'))\Probe.lnk"
$script:turn = 0; $cycle = 'blue','green','magenta','red'
$script:pin = $null
# As the program does it: window, start menu, desktop, pin.
function Change {
  $c = $cycle[$script:turn++ % 4]
  Tell "icon|$d\$c.ico"
  foreach ($l in @($menu, $desk, $script:pin)) { if ($l) { Link $l "$d\$c.ico"; Soft $l } }
  $c
}
function Now {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $p = New-Object Drawing.Bitmap $s.Width, 40
  [Drawing.Graphics]::FromImage($p).CopyFromScreen(0, $s.Height - 44, 0, 0, $p.Size)
  foreach ($y in 14, 20, 26) { for ($x = 100; $x -lt $s.Width; $x += 8) { $c = $p.GetPixel($x, $y); foreach ($k in $rgb.Keys) { $q = $rgb[$k]; if ([Math]::Abs($c.R-$q[0])+[Math]::Abs($c.G-$q[1])+[Math]::Abs($c.B-$q[2]) -lt 90) { return $k } } } }
  'none'
}
function Attempt($name, $do) {
  $r = foreach ($n in 1, 2) {
    $was = Now; $c = Change; $w = [Diagnostics.Stopwatch]::StartNew(); & $do $c; $did = [int]$w.ElapsedMilliseconds
    $t = 'never'
    while ($w.ElapsedMilliseconds -lt 9000) { if ((Now) -eq $c) { $t = "$([int]$w.ElapsedMilliseconds)ms"; break }; Start-Sleep -Milliseconds 100 }
    "$was>$c $t (done $did)"
  }
  $script:out += "$name : " + ($r -join ' | ')
}
function Both($ms) { Start-Sleep -Milliseconds $ms; foreach ($l in @($menu, $desk, $script:pin)) { if ($l) { Soft $l } } }
function All($t) {
  Attempt "$t nothing" { }
  Attempt "$t assoc" { Assoc }
  Attempt "$t again 500" { Both 500 }
  Attempt "$t again 1500" { Both 1500 }
  Attempt "$t again 3000" { Both 3000 }
  Attempt "$t menu only 1500" { Start-Sleep -Milliseconds 1500; Soft $menu }
  if ($script:pin) { Attempt "$t pin only 1500" { Start-Sleep -Milliseconds 1500; Soft $script:pin }
    Attempt "$t pin saved again 1500" { param($c) Start-Sleep -Milliseconds 1500; Link $script:pin "$d\$c.ico"; Soft $script:pin } }
  else { Attempt "$t readd 300" { Tell 'readd|300' }
    Attempt "$t 1000 readd 300" { Start-Sleep 1; Tell 'readd|300' }
    Attempt "$t 1000 flip 300" { Start-Sleep 1; Tell 'flip|300' } }
}
Link $menu "$d\red.ico"; Item $menu; Link $desk "$d\red.ico"; Item $desk; Start-Sleep 5
$a = Start-Process $menu -PassThru; Start-Sleep 5; Look 'B start'
All 'B'
Get-Process Probe | Stop-Process; Start-Sleep 2; Look 'B closed'
$a = Start-Process $menu; Start-Sleep 4; Look 'B started again'
Get-Process Probe | Stop-Process; Start-Sleep 1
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
$script:pin = Get-ChildItem $pins -Filter Probe*.lnk -ea 0 | Select-Object -First 1 -ExpandProperty FullName
$script:turn = 0
$a = Start-Process $menu; Start-Sleep 5; Look 'C start'; 
All 'C'
if (Test-Path "$d\err.txt") { $out += Get-Content "$d\err.txt" -Raw }
$text = ($out -join "`n"); Write-Host $text
for ($i = 0; $i -lt $out.Count; $i += 30) { Write-Host "::notice title=probe::$(($out[$i..($i + 29)] -join "`n").Replace('%','%25').Replace("`r",'').Replace("`n",'%0A'))" }
