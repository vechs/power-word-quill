# Run in Developer PowerShell with the matching MSVC target tools and Windows SDK.
param([ValidateSet('amd64','arm64')][string] $Arch = 'amd64')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$root = (Get-Location).Path
$rustTarget = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$cmakeArch = if ($Arch -eq 'arm64') { 'ARM64' } else { 'x64' }
$work = Join-Path $root ".build/windows-$Arch"
$dest = Join-Path $root "dist/power-word-quill-windows-$Arch"
New-Item -ItemType Directory -Force -Path $work, "$dest/models", "$dest/licenses" | Out-Null

function Get-CheckedFile([string] $Name, [string] $Url, [string] $Sha256) {
    $file = Join-Path $work $Name
    if (!(Test-Path $file)) {
        Invoke-WebRequest -Uri $Url -OutFile "$file.part"
        if ((Get-FileHash "$file.part" -Algorithm SHA256).Hash -ne $Sha256) { throw "Invalid download for $Name" }
        Move-Item "$file.part" $file
    }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $Sha256) { throw "Invalid cached $Name" }
}

Get-CheckedFile 'whisper.tar.gz' 'https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.9.6' '7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445'
Get-CheckedFile 'ggml-small.en-q5_1.bin' 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin' 'bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30'
tar.exe -xzf "$work/whisper.tar.gz" -C $work
if ($LASTEXITCODE) { throw 'Cannot unpack whisper.cpp' }
$source = Join-Path $work 'whisper.cpp-1.9.6'
cmake -S Native -B "$work/native" -A $cmakeArch "-DWHISPER_SOURCE=$source" -DGGML_OPENMP=OFF -DGGML_VULKAN=OFF
if ($LASTEXITCODE) { throw 'Cannot configure Whisper' }
cmake --build "$work/native" --config Release --target CallWhisper --parallel
if ($LASTEXITCODE) { throw 'Cannot build Whisper' }
$env:POWER_WORD_QUILL_WINDOWS_RESOURCE = "$work/quill.res"
Push-Location Desktop/assets
try {
    rc.exe /nologo /fo $env:POWER_WORD_QUILL_WINDOWS_RESOURCE windows.rc
    if ($LASTEXITCODE) { throw 'Cannot compile the application icon and version information' }
} finally { Pop-Location }
$env:CALL_NOTES_WHISPER_LIB_DIR = "$work/native/Release"
cargo build --locked --manifest-path Desktop/Cargo.toml --features live-whisper --release --target $rustTarget --target-dir "$work/rust"
if ($LASTEXITCODE) { throw 'Cannot build the desktop' }
Copy-Item "$work/rust/$rustTarget/release/power-word-quill.exe" $dest
Copy-Item "$work/native/Release/CallWhisper.dll" $dest
Copy-Item "$work/ggml-small.en-q5_1.bin" "$dest/models"
Copy-Item "$source/LICENSE" "$dest/licenses/Whisper.txt"
Copy-Item 'vendor/gpui/LICENSE-APACHE' "$dest/licenses/GPUI.txt"
Copy-Item 'README.md' $dest
foreach ($program in 'ffmpeg.exe', 'tesseract.exe', 'pdftotext.exe') {
    if (!(Get-Command $program -ErrorAction SilentlyContinue)) { Write-Warning "Add $program to PATH before use." }
}
Write-Output "Built $dest"
