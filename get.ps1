# claudev installer for Windows. No admin rights, Python or build tools needed.
#   irm https://github.com/wantonmeeman/claudev/releases/latest/download/get.ps1 | iex
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # the progress bar makes downloads many times slower
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
# CLAUDEV_FROM: testing, take the download from a folder instead
$from = if ($env:CLAUDEV_FROM) { $env:CLAUDEV_FROM } else { "https://github.com/wantonmeeman/claudev/releases/latest/download" }
$name = "claudev-windows-x64.zip"
# Over SSH the desktop looks for the program here, so the folder is fixed.
$bin = "$HOME\claude-voice\bin"

# Which computer is this? Asked here, or set $env:CLAUDEV_SETUP to one, host or desktop (and $env:CLAUDEV_SERVER).
$setup = $env:CLAUDEV_SETUP
if (-not $setup) {
    $setup = "one"
    if ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
        Write-Host "How will you use claudev?"
        Write-Host "  1) One computer: Claude runs here, and I talk to it here"
        Write-Host "  2) Two computers, and Claude runs on THIS one"
        Write-Host "  3) Two computers, and I TALK from this one"
        $setup = switch (Read-Host "Choose 1, 2 or 3 [1]") { "2" { "host" } "3" { "desktop" } default { "one" } }
    }
}
if ($setup -notin "one", "host", "desktop") { throw "CLAUDEV_SETUP is one, host or desktop" }

$temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
New-Item -ItemType Directory $temp | Out-Null
try {
    Write-Host "Downloading claudev..."
    foreach ($file in $name, "$name.sha256") {
        if ($env:CLAUDEV_FROM) { Copy-Item (Join-Path $from $file) $temp }
        else { Invoke-WebRequest "$from/$file" -OutFile "$temp\$file" -UseBasicParsing }
    }
    $expected = (Get-Content "$temp\$name.sha256" -Raw).Split(" ")[0]
    if ((Get-FileHash "$temp\$name" -Algorithm SHA256).Hash -ne $expected) { throw "The download is damaged. Run the installer again." }
    New-Item -ItemType Directory -Force $bin | Out-Null
    try { Expand-Archive "$temp\$name" $bin -Force }
    catch { throw "Could not replace the files. Close claudev and claude-voice, then run this again. ($_)" }
} finally { Remove-Item -Recurse -Force $temp }

# 1.x put shortcuts to its scripts here; left in place they could be found first
foreach ($old in "$HOME\.local\bin\claudev.cmd", "$HOME\.local\bin\claude-voice.cmd") {
    if ((Test-Path $old) -and (Select-String -Path $old -Pattern "term\.py|claude-voice\.ps1" -Quiet)) { Remove-Item $old }
}

$path = [Environment]::GetEnvironmentVariable("Path", "User")
if (($path -split ";") -notcontains $bin) {
    [Environment]::SetEnvironmentVariable("Path", "$bin;$path", "User")
    $env:Path = "$bin;$env:Path"
}
$first = "The first start downloads the speech model (about 650 MB) onto the computer running Claude."
Write-Host ""
if ($setup -eq "one") {
    & "$bin\claude-voice.exe" doctor
    Write-Host ""
    Write-Host "Next: open a new terminal and run claudev, then claude-voice in a second one."
    Write-Host $first
} elseif ($setup -eq "host") {
    & "$bin\claude-voice.exe" doctor host
    Write-Host ""
    $sshd = Get-Service sshd -ErrorAction SilentlyContinue
    if ($sshd -and $sshd.Status -eq "Running") { Write-Host "The SSH server is running." }
    else {
        Write-Host "Set up SSH. In PowerShell run as administrator:"
        Write-Host "    Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0"
        Write-Host "    Set-Service sshd -StartupType Automatic; Start-Service sshd"
    }
    Write-Host "Next: run this installer on the computer you talk from, choose 3, and give it this address:"
    Write-Host "    $env:USERNAME@$env:COMPUTERNAME.local"
    Write-Host "Then open a new terminal here and start Claude with claudev."
    Write-Host $first
} else {
    $server = $env:CLAUDEV_SERVER
    if (-not $server) { $server = Read-Host "Address of the computer running Claude (user@host)" }
    if ($server -notmatch '^[A-Za-z0-9@._:-]+$') { throw "That does not look like user@host. Run the installer again." }
    $hostSystem = $env:CLAUDEV_HOST
    if (-not $hostSystem -and [Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
        $hostSystem = switch (Read-Host "What does that computer run? 1) Windows 2) Linux 3) Mac [1]") { "2" { "linux" } "3" { "mac" } default { "windows" } }
    }
    if (-not $hostSystem) { $hostSystem = "windows" }
    if ($hostSystem -notin "windows", "linux", "mac") { throw "CLAUDEV_HOST is windows, linux or mac" }
    $remote = if ($hostSystem -eq "windows") { ".\claude-voice\bin\claude-voice.exe doctor host" }
              else { "claude-voice/bin/claude-voice doctor host" }
    $file = "$HOME\claude-voice\config.json"
    $config = if (Test-Path $file) { Get-Content $file -Raw | ConvertFrom-Json } else { New-Object PSObject }
    $config | Add-Member -NotePropertyName server -NotePropertyValue $server -Force   # other settings stay
    $config | Add-Member -NotePropertyName host -NotePropertyValue $hostSystem -Force
    [IO.File]::WriteAllText($file, ($config | ConvertTo-Json))
    Write-Host "Checking SSH to $server..."
    # cmd, so that ssh writing to stderr is not treated as a PowerShell error
    $problem = "$(cmd /c "ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new $server exit 2>&1")"
    if (-not $LASTEXITCODE) {
        Write-Host "  ok      SSH works without a password"
        cmd /c "ssh -o BatchMode=yes $server $remote"
        if ($LASTEXITCODE) { Write-Host "  Fix what is MISSING on $server. If claudev is not there yet, run this installer on it and choose 2." }
    } elseif ($problem -match "Permission denied") {
        Write-Host "  ok      $server answers, and wants a password. That works: claude-voice asks for it when it starts."
        Write-Host "  To stop being asked, set up a key once:"
        Write-Host "      ssh-keygen -t ed25519      (press Enter at each question; skip if you have a key)"
        Write-Host "  then add the line in $HOME\.ssh\id_ed25519.pub to the other computer:"
        if ($hostSystem -eq "windows") { Write-Host "      https://learn.microsoft.com/windows-server/administration/openssh/openssh_keymanagement" }
        else { Write-Host "      type `$HOME\.ssh\id_ed25519.pub | ssh $server `"cat >> .ssh/authorized_keys`"" }
        if ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
            Write-Host "  Checking the other computer (your password is needed once):"
            ssh $server $remote
            if ($LASTEXITCODE) { Write-Host "  If claudev is not there yet, run this installer on $server and choose 2." }
        }
    } else {
        Write-Host "  Could not reach $server`: $problem"
        Write-Host "  Check the address and that its SSH server is on, then run claude-voice."
    }
    Write-Host ""
    Write-Host "Next: start claudev on $server, then open a new terminal here and run claude-voice."
}
