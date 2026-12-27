# Called only after hash, package and loader checks. Paths are data, never script text.
$ErrorActionPreference = 'Stop'
$old = Join-Path $env:PWQ_STAGE 'previous'
$exe = Join-Path $env:PWQ_INSTALL 'power-word-quill.exe'
$installed = $false
try {
    foreach ($id in @($env:PWQ_PARENT, $env:PWQ_HELPER)) {
        $process = Get-Process -Id ([int]$id) -ErrorAction SilentlyContinue
        if ($process -and !$process.WaitForExit(30000)) { return }
    }
    [IO.Directory]::Move($env:PWQ_INSTALL, $old)
    try {
        [IO.Directory]::Move($env:PWQ_CANDIDATE, $env:PWQ_INSTALL)
        Start-Process -FilePath $exe
        $installed = $true
    } catch {
        if (Test-Path -LiteralPath $env:PWQ_INSTALL) {
            [IO.Directory]::Move($env:PWQ_INSTALL, $env:PWQ_CANDIDATE)
        }
        [IO.Directory]::Move($old, $env:PWQ_INSTALL)
        Start-Process -FilePath $exe
    }
} finally {
    if ($installed -or !(Test-Path -LiteralPath $old)) {
        Remove-Item -LiteralPath $env:PWQ_STAGE -Recurse -Force
    }
}
