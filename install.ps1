# Host setup: virtual environment, dependencies, and the `claudev` command.
$ErrorActionPreference = "Stop"
py -3 -m venv "$PSScriptRoot\.venv"
if ($LASTEXITCODE) { throw "Python 3.11 or newer is required (https://python.org)" }
& "$PSScriptRoot\.venv\Scripts\python.exe" -m pip install -r "$PSScriptRoot\requirements.txt"
if ($LASTEXITCODE) { throw "pip install failed" }
$bin = "$HOME\.local\bin"   # Claude Code's own folder, normally on PATH
New-Item -ItemType Directory -Force $bin | Out-Null
Set-Content "$bin\claudev.cmd" -Encoding Ascii "@`"$PSScriptRoot\.venv\Scripts\python.exe`" `"$PSScriptRoot\term.py`" %*"
Set-Content "$bin\claude-voice.cmd" -Encoding Ascii "@powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\claude-voice.ps1`" %*"
if (($env:Path -split ";") -notcontains $bin) { Write-Warning "Add $bin to your PATH to use claudev." }
Write-Host "Done. Start Claude with claudev, then talk to it with claude-voice."
