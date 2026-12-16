# Builds the run's source, as the signed-in account. Lives in $W\bin, where W is the run's work
# folder. Source, build, Cargo's and Zig's caches and temporary files all stay in W.
param([string]$SourceDir)
$ProgressPreference = 'SilentlyContinue'

$W = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $SourceDir) { $SourceDir = Join-Path $W 'src' }
# ~\.cargo\bin holds rustup's proxies; the toolchains stay in the template's ~\.rustup.
$env:Path = "$W\bin;$HOME\.cargo\bin;$HOME\.local\zig-0.17.0;$env:Path"
$env:CARGO_HOME = Join-Path $W 'cargo'
$env:ZIG_GLOBAL_CACHE_DIR = Join-Path $W 'zig-cache'
$env:ZIG_LOCAL_CACHE_DIR = Join-Path $W 'zig-cache\local'
$env:TEMP = Join-Path $W 'tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Force -Path $env:CARGO_HOME, $env:ZIG_LOCAL_CACHE_DIR, $env:TEMP | Out-Null
$env:LIBGHOSTTY_VT_SYS_OPTIMIZE = 'ReleaseFast'
$env:CARGO_TARGET_DIR = Join-Path $W 'target'
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '6' }
$env:CARGO_PROFILE_DEV_DEBUG = '1'
$env:CARGO_INCREMENTAL = '0'

if (Test-Path "$W\rune.tar") {
    New-Item -ItemType Directory -Force -Path "$env:CARGO_HOME\git\db" -ErrorAction Stop | Out-Null
    & tar.exe -xf "$W\rune.tar" -C "$env:CARGO_HOME\git\db"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Remove-Item "$W\rune.tar"
    Write-Host "Seeded Rune git database in $env:CARGO_HOME\git\db"
}
Set-Location $SourceDir
$package = if ($env:MUXY_E2E_PACKAGE) { $env:MUXY_E2E_PACKAGE } else { 'muxy-app' }
$app = if ($env:MUXY_E2E_BINARY) { $env:MUXY_E2E_BINARY } else { 'muxy-app' }
if ($package -notmatch '^[\w][\w-]*$' -or $app -notmatch '^[\w][\w-]*$') { throw 'Invalid app package or binary name' }
$features = if ($package -eq 'muxy-app-next') { '--features muxy-app-next/tooling' }
# Cargo writes progress to stderr; going through cmd keeps PowerShell from turning it into errors.
& cmd.exe /d /c "cargo build --locked -p $package --bin $app $features -p muxy-cli --bin muxy -p muxy-server --bin muxy-server 2>&1"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$builds = foreach ($binary in $app, 'muxy', 'muxy-server') {
    if ($binary -eq 'muxy-next') {
        if (-not (Test-Path "$env:CARGO_TARGET_DIR\debug\$binary.exe" -PathType Leaf)) { throw "$binary.exe missing" }
        continue
    }
    # Capturing the output makes PowerShell wait for the GUI-subsystem app.
    $info = (& (Join-Path $env:CARGO_TARGET_DIR "debug\$binary.exe") --build-info | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $info) { [Console]::Error.WriteLine("$binary --build-info failed"); exit 1 }
    "${binary}: $info" | Write-Host
    $info
}
if (@($builds | Sort-Object -Unique).Count -ne 1) {
    [Console]::Error.WriteLine('The binaries report different builds')
    exit 1
}
