$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Select-String '^version = "([^"]+)"' "$root/Cargo.toml").Matches[0].Groups[1].Value
# The same rule as in crates/imusic/build.rs: build 38 of GitHub Actions is 0.3.8.
if ($env:IMUSIC_BUILD_NUMBER) {
    $n = [int]$env:IMUSIC_BUILD_NUMBER
    $version = "{0}.{1}.{2}" -f [math]::Floor($n / 100), ([math]::Floor($n / 10) % 10), ($n % 10)
}
$out = New-Item -ItemType Directory -Force -Path "$root/dist/windows"
# x86_64 или aarch64, смотря для чего собирает rustc.
$arch = (rustc -vV | Select-String '^host: ([^-]+)').Matches[0].Groups[1].Value
$portable = Join-Path $out "CielMusic-$version-windows-$arch.exe"
$setup = Join-Path $out "CielMusic-$version-windows-$arch-Setup.exe"
Copy-Item "$root/target/release/CielMusic.exe" $portable -Force
Copy-Item $portable $setup -Force
# Setup removes this trailer when it installs the portable payload.
[IO.File]::AppendAllText($setup, "CielMusic.Setup.v1", [Text.Encoding]::ASCII)
Get-Item $portable, $setup
