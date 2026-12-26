# Guest account; input must come from export-source.py. Lives in $W\bin, where W is the run's
# work folder: imports W\source.tar into W\src and keeps the old tree as W\src-previous.*.
param([string]$Archive)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$W = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $Archive) { $Archive = Join-Path $W 'source.tar' }
# The work folder under ~\work is the sandbox: mark it so the guest helper's fixtures run.
$share = Join-Path $W 'share'
New-Item -ItemType Directory -Force -Path $share | Out-Null
if (-not (Test-Path (Join-Path $share 'managed'))) { Set-Content -Path (Join-Path $share 'managed') -Value 'Muxy E2E work folder' }
$srcDir = $W
$target = Join-Path $W 'src'
$stage = Join-Path $srcDir ('.src-import.' + [IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    & tar.exe -xmf $Archive -C $stage
    if ($LASTEXITCODE -ne 0) { throw "tar failed with exit code $LASTEXITCODE" }
    foreach ($required in 'Cargo.toml', 'Cargo.lock', 'crates\muxy-app\Cargo.toml') {
        if (-not (Test-Path (Join-Path $stage $required))) { throw "The archive has no $required" }
    }
    if (Test-Path $target) {
        # Extracted files carry the import time. Unchanged ones keep the old time,
        # so Cargo reuses their build.
        $old = (Resolve-Path $target).Path
        foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File -Force) {
            $previousFile = Join-Path $old $file.FullName.Substring($stage.Length + 1)
            if ((Test-Path -LiteralPath $previousFile -PathType Leaf) -and
                (Get-Item -LiteralPath $previousFile).Length -eq $file.Length -and
                (Get-FileHash -LiteralPath $previousFile).Hash -eq (Get-FileHash -LiteralPath $file.FullName).Hash) {
                $file.LastWriteTimeUtc = (Get-Item -LiteralPath $previousFile).LastWriteTimeUtc
            }
        }
        $previous = Join-Path $srcDir ('src-previous.' + [IO.Path]::GetRandomFileName())
        Move-Item $target $previous
        "Previous source: $previous"
    }
    Move-Item $stage $target
    $stage = $null
} finally {
    if ($stage) { Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }
}
"Source ready: $target"
