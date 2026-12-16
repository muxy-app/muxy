# Starts the app on the signed-in account's desktop and returns once it runs. Lives in $W\bin,
# where W is the run's work folder; the build, profile and logs are all in W.
# Set MUXY_E2E_HIDE_CLI to start it with no muxy on its PATH.
$ErrorActionPreference = 'Stop'

$W = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$debugDir = Join-Path $W 'target\debug'
$binary = if ($env:MUXY_E2E_BINARY) { $env:MUXY_E2E_BINARY } else { 'muxy-app' }
if ($binary -notmatch '^[\w][\w-]*$') { throw 'Invalid app binary name' }
$share = Join-Path $W 'share'
$env:Path = if ($env:MUXY_E2E_HIDE_CLI) {
    (($env:Path -split ';') | Where-Object { $_ -and $_ -ne $debugDir }) -join ';'
} else { "$W\bin;$debugDir;$HOME\.cargo\bin;$HOME\.local\bin;$env:Path" }
$env:MUXY_DIR = Join-Path $W 'state'
$env:MUXY_SERVER_BIN = Join-Path $debugDir 'muxy-server.exe'
New-Item -ItemType Directory -Force -Path $env:MUXY_DIR, $share | Out-Null

# Redirecting through Start-Process would let the app inherit swiftvm exec's
# pipes, and exec would then wait for the app to quit. cmd.exe, started
# through the shell, inherits nothing and writes the logs instead.
$arguments = ($args | ForEach-Object { "`"$_`"" }) -join ' '
$command = "`"$debugDir\$binary.exe`" $arguments >>`"$share\app.log`" 2>>`"$share\app.err.log`""
$shell = Start-Process cmd.exe -ArgumentList '/d', '/c', "`"$command`"" -PassThru -WindowStyle Hidden `
    -WorkingDirectory $HOME

$deadline = (Get-Date).AddSeconds(10)
do {
    $app = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($shell.Id) AND Name = '$binary.exe'"
    if ($app) { break }
    Start-Sleep -Milliseconds 200
} while ((Get-Date) -lt $deadline -and -not $shell.HasExited)
if (-not $app) { throw "$binary did not start; see $share\app.err.log" }

[IO.File]::WriteAllText((Join-Path $share 'app.pid'), "$($app.ProcessId)")
"$binary started with pid $($app.ProcessId)"
