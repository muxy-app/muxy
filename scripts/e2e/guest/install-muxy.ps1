# Builds an optimized Muxy from $W\src and installs it for the signed-in
# user, with Desktop and Start menu shortcuts and `muxy` on the PATH. Lives in $W\bin, where W
# is the run's work folder. `e2e up` doesn't copy it, and no step runs it.
# It installs outside W (%LOCALAPPDATA%\Programs\Muxy, the shortcuts, the user PATH): undo all
# three before the lease is released, or the VM keeps them for the next project.
$ProgressPreference = 'SilentlyContinue'

$W = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$env:Path = "$W\bin;$HOME\.cargo\bin;$HOME\.local\zig-0.17.0;$env:Path"
$env:CARGO_HOME = Join-Path $W 'cargo'
$env:ZIG_GLOBAL_CACHE_DIR = Join-Path $W 'zig-cache'
$env:LIBGHOSTTY_VT_SYS_OPTIMIZE = 'ReleaseFast'
$env:CARGO_TARGET_DIR = Join-Path $W 'target-release'
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '8' }

Set-Location (Join-Path $W 'src')
$package = if ($env:MUXY_E2E_PACKAGE) { $env:MUXY_E2E_PACKAGE } else { 'muxy-app' }
$app = if ($env:MUXY_E2E_BINARY) { $env:MUXY_E2E_BINARY } else { 'muxy-app' }
if ($package -notmatch '^[\w][\w-]*$' -or $app -notmatch '^[\w][\w-]*$') { throw 'Invalid app package or binary name' }
& cmd.exe /d /c "cargo build --locked --release -p $package --bin $app -p muxy-cli --bin muxy -p muxy-server --bin muxy-server 2>&1"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$install = Join-Path $env:LOCALAPPDATA 'Programs\Muxy'
# Windows can't replace a running program, so the app and server stop first.
Get-Process -Name $app -ErrorAction SilentlyContinue | Stop-Process -Force
if (Test-Path "$install\muxy.exe") { & "$install\muxy.exe" server stop --force *> $null }
Get-Process muxy-server -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force -Path $install | Out-Null
foreach ($binary in $app, 'muxy', 'muxy-server') {
    Copy-Item (Join-Path $env:CARGO_TARGET_DIR "release\$binary.exe") $install -Force
}

$path = @([Environment]::GetEnvironmentVariable('Path', 'User') -split ';' | Where-Object { $_ })
if ($path -notcontains $install) {
    [Environment]::SetEnvironmentVariable('Path', (($path + $install) -join ';'), 'User')
}

$shell = New-Object -ComObject WScript.Shell
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Muxy.lnk'
foreach ($link in (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Muxy.lnk'), $startMenu) {
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = Join-Path $install "$app.exe"
    $shortcut.WorkingDirectory = $HOME
    $shortcut.Save()
}

foreach ($binary in $app, 'muxy', 'muxy-server') {
    if ($binary -eq 'muxy-next') { "${binary}: --build-info unavailable"; continue }
    "${binary}: $((& (Join-Path $install "$binary.exe") --build-info | Out-String).Trim())"
}
"Installed in $install"
