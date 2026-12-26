# Install the Rust version on Windows. Builds from source (needs https://rustup.rs).
$ErrorActionPreference = "Stop"
$ort = "1.22.0"
$bin = "$PSScriptRoot\bin"
New-Item -ItemType Directory -Force $bin | Out-Null
if (-not (Test-Path "$bin\onnxruntime.dll")) {
    $temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $temp | Out-Null
    Invoke-WebRequest "https://github.com/microsoft/onnxruntime/releases/download/v$ort/onnxruntime-win-x64-$ort.zip" -OutFile "$temp\ort.zip" -UseBasicParsing
    Expand-Archive "$temp\ort.zip" $temp
    Copy-Item "$temp\onnxruntime-win-x64-$ort\lib\onnxruntime.dll" $bin
    Remove-Item -Recurse -Force $temp
}
Push-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE) { Pop-Location; throw "build failed" }
Pop-Location
Copy-Item "$PSScriptRoot\target\release\claudev.exe", "$PSScriptRoot\target\release\claude-voice.exe" $bin
if (($env:Path -split ";") -notcontains $bin) { Write-Warning "Add $bin to your PATH." }
Write-Host "Done. Check with: claude-voice doctor"
