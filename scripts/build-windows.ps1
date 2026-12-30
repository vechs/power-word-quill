# Native Windows path for Developer PowerShell and scripts/build.sh under Git Bash.
param(
    [ValidateSet('amd64','arm64')][string] $Arch = 'amd64',
    [ValidateSet('release','fast-dev')][string] $DesktopProfile = 'release'
)
if ($DesktopProfile -eq 'fast-dev' -and $env:PWQ_OFFICIAL_DESKTOP -eq '1') {
    throw 'Official packages require the release profile.'
}
$ErrorActionPreference = 'Stop'
if ($env:BUILD_JOBS) {
    if ($env:BUILD_JOBS -notmatch '^[1-9][0-9]*$') { throw 'BUILD_JOBS must be a positive integer.' }
    $env:CMAKE_BUILD_PARALLEL_LEVEL = $env:BUILD_JOBS
    if (!$env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = $env:BUILD_JOBS }
}
$root = Split-Path -Parent $PSScriptRoot
$vcArch = if ($Arch -eq 'arm64') { 'arm64' } else { 'x64' }
if ($env:VSCMD_ARG_TGT_ARCH -ne $vcArch) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (!(Test-Path $vswhere)) { throw 'Install Visual Studio C++ Build Tools with a Windows SDK.' }
    $component = if ($Arch -eq 'arm64') { 'ARM64' } else { 'x86.x64' }
    $vs = & $vswhere -latest -products '*' -requires "Microsoft.VisualStudio.Component.VC.Tools.$component" -property installationPath
    if (!$vs) { throw "Install the Visual Studio C++ tools for $Arch." }
    & "$vs\Common7\Tools\Launch-VsDevShell.ps1" -Arch $Arch -SkipAutomaticLocation
}
Set-Location -LiteralPath $root
$version = python scripts/release-version.py
if ($LASTEXITCODE) { throw 'Check the release version metadata.' }
$rustTarget = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$cmakeArch = if ($Arch -eq 'arm64') { 'ARM64' } else { 'x64' }
$work = Join-Path $root ".build/windows-$Arch"
$name = "power-word-quill-windows-$Arch"
$outputDir = Join-Path $root 'dist'
if ($DesktopProfile -eq 'fast-dev') { $outputDir = Join-Path $outputDir 'fast-dev' }
$dest = Join-Path $outputDir $name
$tar = Join-Path $env:SystemRoot 'System32\tar.exe'
New-Item -ItemType Directory -Force -Path $work, "$outputDir" | Out-Null

function Get-CheckedFile([string] $Name, [string] $Url, [string] $Sha256) {
    $file = Join-Path $work $Name
    if (!(Test-Path $file)) {
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile "$file.part"
        if ((Get-FileHash "$file.part" -Algorithm SHA256).Hash -ne $Sha256) { throw "Invalid download for $Name" }
        Move-Item "$file.part" $file
    }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $Sha256) { throw "Invalid cached $Name" }
}

Get-CheckedFile 'whisper.tar.gz' 'https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.9.6' '7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445'
$modelPlan = python scripts/whisper-models.py
if ($LASTEXITCODE) { throw 'Invalid Whisper model selection.' }
foreach ($entry in $modelPlan) {
    $file, $url, $digest = $entry -split ' '
    Get-CheckedFile $file $url $digest
}
& $tar -xzf "$work/whisper.tar.gz" -C $work
if ($LASTEXITCODE) { throw 'Cannot unpack whisper.cpp' }
$source = Join-Path $work 'whisper.cpp-1.9.6'
$native = Join-Path $work 'whisper-adapter/Release'
$dll = Join-Path $native 'CallWhisper.dll'
$lib = Join-Path $native 'CallWhisper.lib'
if ($env:PWQ_NATIVE_CACHE_HIT -ne 'true' -or
    !(Test-Path -PathType Leaf $dll) -or !(Test-Path -PathType Leaf $lib) -or
    !(Get-Item $dll).Length -or !(Get-Item $lib).Length) {
    # ggml rejects MSVC's cl.exe on ARM when GGML_NATIVE is off. Use the
    # Visual Studio ClangCL toolset to keep the DLL portable across ARM CPUs.
    $toolset = @()
    if ($Arch -eq 'arm64') { $toolset = @('-T', 'ClangCL') }
    cmake -S adapters/whisper -B "$work/whisper-adapter" -A $cmakeArch @toolset "-DWHISPER_SOURCE=$source" -DGGML_OPENMP=OFF -DGGML_VULKAN=OFF
    if ($LASTEXITCODE) { throw 'Cannot configure Whisper' }
    cmake --build "$work/whisper-adapter" --config Release --target CallWhisper
    if ($LASTEXITCODE) { throw 'Cannot build Whisper' }
}
$exports = & dumpbin.exe /nologo /exports $dll
if ($LASTEXITCODE) { throw 'Cannot inspect Whisper exports' }
foreach ($symbol in (Get-Content adapters/whisper/CallWhisper.def | Select-Object -Skip 2)) {
    $symbol = $symbol.Trim()
    if ($symbol -and !($exports -cmatch "\s$symbol(\s|$)")) { throw "Missing Whisper export $symbol" }
}
if ($env:PWQ_PREPARE_NATIVE -eq '1') { return }
$env:POWER_WORD_QUILL_WINDOWS_RESOURCE = "$work/quill.res"
Push-Location platform/windows
try {
    rc.exe /nologo /fo $env:POWER_WORD_QUILL_WINDOWS_RESOURCE windows.rc
    if ($LASTEXITCODE) { throw 'Cannot compile the application icon and version information' }
} finally { Pop-Location }
$env:CALL_NOTES_WHISPER_LIB_DIR = $native
# Some ARM64 SDKs only ship the x64 shader compiler. Its D3D11 bytecode is
# independent of the CPU that runs fxc. Prefer the native SDK tool when present.
if (!$env:GPUI_FXC_PATH -and $env:WindowsSdkVerBinPath) {
    foreach ($cpu in @($vcArch, 'x64')) {
        $fxc = Join-Path $env:WindowsSdkVerBinPath "$cpu/fxc.exe"
        if (Test-Path -PathType Leaf $fxc) {
            $env:GPUI_FXC_PATH = $fxc
            break
        }
    }
}
cargo build --locked -p power-word-quill --features live-whisper --profile $DesktopProfile --target $rustTarget --target-dir "$work/rust"
if ($LASTEXITCODE) { throw 'Cannot build the desktop' }
# Never package stale notices or files from an already extracted installation.
$stage = Join-Path $work ([guid]::NewGuid().ToString())
$pkg = Join-Path $stage $name
$zip = "$name.zip"
try {
    New-Item -ItemType Directory -Force -Path "$pkg/models", "$pkg/licenses" | Out-Null
    Copy-Item "$work/rust/$rustTarget/$DesktopProfile/power-word-quill.exe" $pkg
    Copy-Item $dll $pkg
    $imports = & dumpbin.exe /nologo /dependents "$pkg/power-word-quill.exe"
    if ($LASTEXITCODE -or !($imports -match '^\s*CallWhisper\.dll\s*$')) { throw 'Missing Whisper DLL dependency' }
    python scripts/whisper-models.py --stage "$work" "$pkg/models"
    if ($LASTEXITCODE) { throw 'Could not stage Whisper models.' }
    Copy-Item "$source/LICENSE" "$pkg/licenses/Whisper.txt"
    Copy-Item 'vendor/gpui/LICENSE-APACHE' "$pkg/licenses/GPUI.txt"
    Copy-Item 'README.md' $pkg
    Set-Content -Encoding ascii "$pkg/VERSION" $version
    Set-Content -Encoding ascii "$pkg/BUILD_TARGET" $rustTarget
    python scripts/package-rust-licenses.py "$pkg/licenses" $rustTarget
    if ($LASTEXITCODE) { throw 'Could not collect Rust notices.' }
    & $tar -a -cf "$stage/$zip" -C $stage $name
    if ($LASTEXITCODE) { throw 'Could not package the Windows build.' }
    $digest = (Get-FileHash "$stage/$zip" -Algorithm SHA256).Hash.ToLowerInvariant()
    Move-Item -Force "$stage/$zip" "$outputDir/$zip"
    [IO.File]::WriteAllText("$outputDir/$zip.sha256", "$digest  $zip`n", [Text.Encoding]::ASCII)
    Copy-Item -Recurse -Force $pkg "$outputDir"
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
foreach ($program in 'ffmpeg.exe', 'ffprobe.exe', 'tesseract.exe', 'pdftotext.exe') {
    if (!(Get-Command $program -ErrorAction SilentlyContinue)) { Write-Warning "Add $program to PATH before use." }
}
Write-Output "Built $dest"
