# Desktop half of claude-voice. Windows PowerShell 5.1, nothing to install.
# Hold (or tap, with -Mode toggle) the talk key to speak; Claude's reply is read aloud. Your game keeps focus.
# Flags are parsed by hand because PowerShell has no --long form.
$server = ""            # user@host
$mode = "hold"          # hold: release sends; toggle: press again sends
$autosend = "on"        # off: words are typed, say "send" to submit
$talkkey = "~"
$repeatkey = "PageUp"   # tap: say the last reply again
$mutekey = "PageDown"   # tap: turn reading replies aloud on and off
$unmuted = $false       # start with reading on (it starts off)
$rate = 5               # speech speed, 1-10
$volume = 5             # 1-10
$localbridge = ""       # testing: run the bridge on this machine instead of over SSH
$testwav = ""           # testing: send this WAV, print the reply, exit

$flags = @{
    "--server" = "server"; "-s" = "server"; "--mode" = "mode"; "-m" = "mode"
    "--autosend" = "autosend"; "-a" = "autosend"; "--talkkey" = "talkkey"; "-tk" = "talkkey"
    "--repeatkey" = "repeatkey"; "-rk" = "repeatkey"; "--mutekey" = "mutekey"; "-mk" = "mutekey"
    "--unmuted" = "unmuted"; "-u" = "unmuted"; "--rate" = "rate"; "-r" = "rate"
    "--volume" = "volume"; "-v" = "volume"; "--localbridge" = "localbridge"; "--testwav" = "testwav"
}
# config.json next to this script changes the defaults above; flags override it.
$configFile = Join-Path $PSScriptRoot "config.json"
if (Test-Path $configFile) {
    $settings = "server", "mode", "autosend", "talkkey", "repeatkey", "mutekey", "unmuted", "rate", "volume"
    foreach ($entry in (Get-Content $configFile -Raw | ConvertFrom-Json).PSObject.Properties) {
        if ($entry.Name -notin $settings) { throw "Unknown setting '$($entry.Name)' in config.json. Settings: $($settings -join ', ')" }
        Set-Variable $entry.Name $entry.Value
    }
}
for ($i = 0; $i -lt $args.Count; $i++) {
    $flag = [string]$args[$i]
    $name = $flags[$flag]
    if (-not $name) { throw "Unknown flag '$flag'. Flags: $(($flags.Keys | Sort-Object) -join ' ')" }
    if ($name -eq "unmuted") { $unmuted = $true; continue }
    if ($i + 1 -ge $args.Count) { throw "$flag needs a value" }
    Set-Variable $name ([string]$args[++$i])
}
if (-not $server -and -not $localbridge) { throw "No server. Use --server user@host, or set 'server' in config.json next to this script." }
if ($mode -notin "hold", "toggle") { throw "--mode takes hold or toggle" }
if ($autosend -notin "on", "off") { throw "--autosend takes on or off" }
foreach ($name in "rate", "volume") {
    $value = (Get-Variable $name).Value
    if ("$value" -notmatch '^([1-9]|10)$') { throw "--$name takes a number from 1 to 10" }
    Set-Variable $name ([int]$value)
}
$ErrorActionPreference = "Stop"
$version = "1.1.0"

Add-Type -AssemblyName System.Speech, System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;

public static class Voice {
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);

    [StructLayout(LayoutKind.Sequential)]
    struct Format { public ushort tag, channels; public uint rate, bytesPerSec; public ushort align, bits, extra; }
    [StructLayout(LayoutKind.Sequential)]
    struct Header { public IntPtr data; public uint length, recorded; public IntPtr user; public uint flags, loops; public IntPtr next, reserved; }

    [DllImport("winmm.dll")] static extern int waveInOpen(out IntPtr h, int device, ref Format f, IntPtr cb, IntPtr inst, int flags);
    [DllImport("winmm.dll")] static extern int waveInPrepareHeader(IntPtr h, IntPtr hdr, int size);
    [DllImport("winmm.dll")] static extern int waveInUnprepareHeader(IntPtr h, IntPtr hdr, int size);
    [DllImport("winmm.dll")] static extern int waveInAddBuffer(IntPtr h, IntPtr hdr, int size);
    [DllImport("winmm.dll")] static extern int waveInStart(IntPtr h);
    [DllImport("winmm.dll")] static extern int waveInReset(IntPtr h);
    [DllImport("winmm.dll")] static extern int waveInClose(IntPtr h);

    const int Seconds = 120, Bytes = 16000 * 2 * Seconds;
    static IntPtr handle, buffer, header;

    public static void StartRecording() {
        var f = new Format { tag = 1, channels = 1, rate = 16000, bytesPerSec = 32000, align = 2, bits = 16 };
        int error = waveInOpen(out handle, -1, ref f, IntPtr.Zero, IntPtr.Zero, 0);
        if (error != 0) throw new Exception("No microphone (waveInOpen " + error + ")");
        buffer = Marshal.AllocHGlobal(Bytes);
        header = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(Header)));
        Marshal.StructureToPtr(new Header { data = buffer, length = Bytes }, header, false);
        int size = Marshal.SizeOf(typeof(Header));
        waveInPrepareHeader(handle, header, size);
        waveInAddBuffer(handle, header, size);
        waveInStart(handle);
    }

    public static byte[] StopRecording() {
        int size = Marshal.SizeOf(typeof(Header));
        waveInReset(handle);
        var done = (Header)Marshal.PtrToStructure(header, typeof(Header));
        var pcm = new byte[done.recorded];
        Marshal.Copy(buffer, pcm, 0, pcm.Length);
        waveInUnprepareHeader(handle, header, size);
        waveInClose(handle);
        Marshal.FreeHGlobal(buffer);
        Marshal.FreeHGlobal(header);
        var ms = new MemoryStream();
        var w = new BinaryWriter(ms);
        w.Write("RIFF".ToCharArray()); w.Write(36 + pcm.Length); w.Write("WAVEfmt ".ToCharArray());
        w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(16000); w.Write(32000);
        w.Write((short)2); w.Write((short)16); w.Write("data".ToCharArray()); w.Write(pcm.Length); w.Write(pcm);
        return ms.ToArray();
    }
}
"@

# A binding is a key or a combination: F8, Ctrl+1, Ctrl+Shift+V, Alt+XButton1.
# Key names are System.Windows.Forms.Keys names; plain digits work too.
function Get-Binding([string]$text) {
    $modifiers = @{ ctrl = 0x11; control = 0x11; shift = 0x10; alt = 0x12 }
    $parts = @($text -split '[+-]' | ForEach-Object { $_.Trim() })
    $codes = @()
    for ($i = 0; $i -lt $parts.Count - 1; $i++) {
        if (-not $modifiers.ContainsKey($parts[$i])) { throw "Bad key '$text': use Ctrl, Shift or Alt before the key" }
        $codes += $modifiers[$parts[$i]]
    }
    $key = $parts[-1] -replace '^(\d)$', 'D$1'
    if ($key -in '~', '`') { $key = 'Oemtilde' }   # the key left of 1 on a US keyboard
    $codes += [int][System.Windows.Forms.Keys]$key
    , $codes
}
function Test-Down($binding) {
    # The key itself is checked first. Bit 0 means "pressed since the last check", so a quick tap isn't missed.
    $down = ([Voice]::GetAsyncKeyState($binding[-1]) -band 0x8001) -ne 0
    for ($i = 0; $i -lt $binding.Count - 1; $i++) { if (([Voice]::GetAsyncKeyState($binding[$i]) -band 0x8000) -eq 0) { $down = $false } }
    $down
}
$talk = Get-Binding $TalkKey; $repeat = Get-Binding $RepeatKey; $mute = Get-Binding $MuteKey
$reading = [bool]$Unmuted

$tts = New-Object System.Speech.Synthesis.SpeechSynthesizer
$tts.Rate = $Rate - 3       # 5 is a little brisker than the Windows default
$tts.Volume = $Volume * 10
# With reading off nothing is spoken at all.
function Say([string]$text) { if ($reading -and -not $TestWav) { [void]$tts.SpeakAsync($text) } }

$psi = New-Object System.Diagnostics.ProcessStartInfo
if ($LocalBridge) {
    $psi.FileName = Join-Path $LocalBridge ".venv\Scripts\python.exe"
    $psi.Arguments = "-u `"$(Join-Path $LocalBridge 'bridge.py')`""
} else {
    $remote = ".\claude-voice"   # relative to the SSH login folder
    $psi.FileName = "ssh"
    $psi.Arguments = "-T -o ServerAliveInterval=15 $Server $remote\.venv\Scripts\python.exe -u $remote\bridge.py"
}
$psi.UseShellExecute = $false
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$bridge = [System.Diagnostics.Process]::Start($psi)

function Send-Bridge($object) {
    $bridge.StandardInput.WriteLine(($object | ConvertTo-Json -Compress))
    $bridge.StandardInput.Flush()
}

$pending = $bridge.StandardOutput.ReadLineAsync()
$lastReply = New-Object System.Collections.Generic.List[string]
$replyDone = $true
$recording = $false
$held = New-Object System.Collections.Generic.List[string]   # arrived while you were talking
$talkWas = $false; $repeatWas = $false; $muteWas = $false
Write-Host "claude-voice $version  Connecting..."

try {
    while ($true) {
        while ($pending.IsCompleted) {
            $line = $pending.Result
            if ($null -eq $line) { Say "Voice connection lost."; Start-Sleep 3; throw "The bridge closed the connection." }
            $pending = $bridge.StandardOutput.ReadLineAsync()
            try { $msg = $line | ConvertFrom-Json } catch { Write-Host $line; continue }
            switch ($msg.type) {
                "ready" {
                    $how = if ($Mode -eq "hold") { "Hold $TalkKey to talk" } else { "Press $TalkKey to start, again to send" }
                    Write-Host "Ready. $how, $RepeatKey to repeat, $MuteKey to turn reading on and off. Reading is $(if ($reading) { 'on' } else { 'off' }). Ctrl+C quits."
                    Say "Voice ready."
                    if ($TestWav) { Send-Bridge @{ type = "audio"; wav = [Convert]::ToBase64String([IO.File]::ReadAllBytes($TestWav)) } }
                }
                "heard" { Write-Host "You: $($msg.text)" -ForegroundColor Cyan; if ($autosend -eq "off") { Say $msg.text } }   # read back before you send
                "say" {
                    if ($replyDone) { $lastReply.Clear(); $replyDone = $false }
                    $lastReply.Add($msg.text); Write-Host "Claude: $($msg.text)"
                    if ($recording) { $held.Add($msg.text) } else { Say $msg.text }
                }
                "alert" { Write-Host $msg.text -ForegroundColor Magenta; if ($recording) { $held.Add($msg.text) } else { Say $msg.text } }
                "done" { $replyDone = $true; if ($TestWav) { return } }
                "error" { Write-Host $msg.text -ForegroundColor Yellow; Say $msg.text; if ($TestWav) { return } }
            }
        }

        if (-not $TestWav) {
            $down = Test-Down $talk
            $pressed = $down -and -not $talkWas
            $talkWas = $down
            if ($pressed -and -not $recording) {
                $tts.SpeakAsyncCancelAll()   # don't record our own voice
                # mic first, so words spoken during the beep are not lost
                try { [Voice]::StartRecording(); $recording = $true; [Console]::Beep(880, 90); Write-Host "Listening..." }
                catch { Write-Host $_ -ForegroundColor Yellow; Say "No microphone." }
            } elseif ($recording -and $(if ($Mode -eq "hold") { -not $down } else { $pressed })) {
                $recording = $false
                $wav = [Voice]::StopRecording()
                [Console]::Beep(520, 90)
                foreach ($part in $held) { Say $part }
                $held.Clear()
                # under ~0.3 s is an accidental tap
                if ($wav.Length -gt 10000) { Send-Bridge @{ type = "audio"; autosend = ($autosend -eq "on"); wav = [Convert]::ToBase64String($wav) } }
            }

            $muteNow = Test-Down $mute
            if ($muteNow -and -not $muteWas) {
                $reading = -not $reading
                $tts.SpeakAsyncCancelAll()
                $state = if ($reading) { "Reading on." } else { "Reading off." }
                Write-Host $state
                [void]$tts.SpeakAsync($state)   # not Say: "off" must be heard too
            }
            $muteWas = $muteNow

            $repeatNow = Test-Down $repeat
            if ($repeatNow -and -not $repeatWas) { $tts.SpeakAsyncCancelAll(); foreach ($part in $lastReply) { Say $part } }
            $repeatWas = $repeatNow
        }
        Start-Sleep -Milliseconds 100
    }
} finally {
    if ($recording) { [void][Voice]::StopRecording() }
    try { $bridge.StandardInput.Close() } catch {}
    if (-not $bridge.WaitForExit(5000)) { $bridge.Kill() }
    $tts.Dispose()
}
