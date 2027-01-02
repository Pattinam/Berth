# Makes the installer of berth for Windows, as the releases have it. It runs on Windows only.
#
#   tools/package-windows.ps1            into target/package/
#
# It needs Rust with Microsoft's build tools, and Inno Setup 6 (winget install JRSoftware.InnoSetup). Nothing is signed,
# so Windows asks its user before it starts the installer.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"$' | Select-Object -First 1).Matches.Groups[1].Value
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$out = Join-Path (Get-Location) 'target/package'
New-Item -ItemType Directory -Force $out | Out-Null
Remove-Item (Join-Path $out '*.exe') -ErrorAction Ignore

# The C library goes into the program: nobody has to install Microsoft's first.
$env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim()
cargo build --release --locked
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$iscc = Get-Command iscc -ErrorAction Ignore | Select-Object -ExpandProperty Source
if (-not $iscc) {
    $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
        Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup 6 was not found: winget install JRSoftware.InnoSetup' }
$program = (Resolve-Path (Join-Path $target 'release/berth.exe')).Path
& $iscc /Q "/DVersion=$version" "/DSource=$(Get-Location)" "/DProgram=$program" "/DOut=$out" assets/desktop/berth.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Get-ChildItem (Join-Path $out '*.exe')
