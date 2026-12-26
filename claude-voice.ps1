# Desktop half of claudev voice. Windows PowerShell 5.1, nothing to install.
# Hold (or tap, with --mode toggle) the talk key to speak; Claude's reply is read aloud. Focus stays where it is.
# Flags are parsed by hand because PowerShell has no --long form.
$server = ""            # user@host
$mode = "hold"          # hold: release sends; toggle: press again sends
$autosend = "on"        # off: words are typed, say "send" to submit
$talkkey = "~"
$repeatkey = "PageUp"   # tap: say the last reply again
$mutekey = "PageDown"   # tap: turn reading replies aloud on and off
$unmuted = $false       # start with reading on (it starts off)
$focus = "tab"          # on "switch to": tab (select it, focus stays where it is), window (also bring it forward), off
$rate = 5               # speech speed, 1-10
$volume = 5             # 1-10
$localbridge = ""       # testing: run the bridge on this machine instead of over SSH
$testwav = ""           # testing: send this WAV, print the reply, exit

$flags = @{
    "--server" = "server"; "-s" = "server"; "--mode" = "mode"; "-m" = "mode"
    "--autosend" = "autosend"; "-a" = "autosend"; "--talkkey" = "talkkey"; "-tk" = "talkkey"
    "--repeatkey" = "repeatkey"; "-rk" = "repeatkey"; "--mutekey" = "mutekey"; "-mk" = "mutekey"
    "--unmuted" = "unmuted"; "-u" = "unmuted"; "--rate" = "rate"; "-r" = "rate"
    "--volume" = "volume"; "-v" = "volume"; "--focus" = "focus"; "-f" = "focus"
    "--localbridge" = "localbridge"; "--testwav" = "testwav"
}
# config.json next to this script changes the defaults above; flags override it.
$configFile = Join-Path $PSScriptRoot "config.json"
if (Test-Path $configFile) {
    $settings = "server", "mode", "autosend", "talkkey", "repeatkey", "mutekey", "unmuted", "rate", "volume", "focus"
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
# With no server, run everything on this computer if it was installed here.
if (-not $server -and -not $localbridge) {
    if (-not ((Test-Path (Join-Path $PSScriptRoot "bridge.py")) -and (Test-Path (Join-Path $PSScriptRoot ".venv\Scripts\python.exe")))) {
        throw "No server. Use --server user@host, or run install.ps1 here to use this computer."
    }
    $localbridge = $PSScriptRoot
}
if ($focus -notin "tab", "window", "off") { throw "--focus takes tab, window or off" }
if ($mode -notin "hold", "toggle") { throw "--mode takes hold or toggle" }
if ($autosend -notin "on", "off") { throw "--autosend takes on or off" }
foreach ($name in "rate", "volume") {
    $value = (Get-Variable $name).Value
    if ("$value" -notmatch '^([1-9]|10)$') { throw "--$name takes a number from 1 to 10" }
    Set-Variable $name ([int]$value)
}
$ErrorActionPreference = "Stop"
$version = "1.5.0"

Add-Type -AssemblyName System.Speech, System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;

public static class Voice {
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr process);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    public static IntPtr FrontWindow() { return GetForegroundWindow(); }
    static bool IsTerminal(IntPtr window) {
        var name = new System.Text.StringBuilder(256);
        GetClassName(window, name, name.Capacity);
        return name.ToString() == "CASCADIA_HOSTING_WINDOW_CLASS";
    }
    // Watches on its own thread, so focus comes back while the tab selection is still running.
    public static System.Threading.Thread Guard(IntPtr app) {
        var thread = new System.Threading.Thread(() => GiveBack(app, 800));
        thread.IsBackground = true;
        thread.Start();
        return thread;
    }
    // For a short while, hand focus back to your application whenever Windows Terminal takes it.
    // Input is attached to the terminal's thread, never to your application's.
    public static void GiveBack(IntPtr app, int milliseconds) {
        if (app == IntPtr.Zero || IsTerminal(app)) return;   // you were in the terminal: stay there
        var until = DateTime.UtcNow.AddMilliseconds(milliseconds);
        while (DateTime.UtcNow < until) {
            IntPtr front = GetForegroundWindow();
            if (front != app && (front == IntPtr.Zero || IsTerminal(front))) {
                uint mine = GetCurrentThreadId();
                uint theirs = front == IntPtr.Zero ? 0 : GetWindowThreadProcessId(front, IntPtr.Zero);
                if (theirs != 0) AttachThreadInput(mine, theirs, true);
                SetForegroundWindow(app);
                if (theirs != 0) AttachThreadInput(mine, theirs, false);
                if (IsIconic(app)) ShowWindowAsync(app, 9);
            }
            System.Threading.Thread.Sleep(1);
        }
    }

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
    # Paths are relative to the SSH login folder. A Linux or macOS host answers uname; Windows does not.
    $system = "$(cmd /c "ssh -T $Server uname 2>nul")".Trim()
    $remote = if ($system -in "Linux", "Darwin") { "claude-voice/.venv/bin/python -u claude-voice/bridge.py" }
              else { ".\claude-voice\.venv\Scripts\python.exe -u .\claude-voice\bridge.py" }
    $psi.FileName = "ssh"
    $psi.Arguments = "-T -o ServerAliveInterval=15 $Server $remote"
}
$psi.UseShellExecute = $false
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$bridge = [System.Diagnostics.Process]::Start($psi)

# What the mic heard, with filler sounds in yellow and text deleted by "correction" in red.
function Show-Heard($parts) {
    if (-not $parts) { return }
    Write-Host "Heard: " -NoNewline -ForegroundColor DarkGray
    foreach ($part in $parts) {
        $text, $kind = $part
        if ($kind -eq "deleted") { Write-Host $text -NoNewline -ForegroundColor White -BackgroundColor DarkRed }
        elseif ($kind -eq "filler") { Write-Host "[$text]" -NoNewline -ForegroundColor Black -BackgroundColor Yellow }
        else { Write-Host $text -NoNewline -ForegroundColor DarkGray }
    }
    Write-Host ""
}

$waiting = New-Object System.Collections.Generic.List[string]   # typed, not sent yet (--autosend off)
function Update-Waiting([string]$raw, [string]$text) {
    if ($autosend -eq "on") { return }
    if ($raw -match '(?i)\bcorrection\b') {
        foreach ($old in $waiting) { Write-Host "Deleted: $old" -ForegroundColor White -BackgroundColor DarkRed }
        $waiting.Clear()
    }
    if ($text.Trim().TrimEnd(".!?") -in "send", "send it") { $waiting.Clear() }
    elseif ($text.Trim()) { $waiting.Add($text) }
}

# Select the Windows Terminal tab titled like the voice terminal ("2, build"). Runs only on "switch to".
function Select-Tab([string]$title) {
    if ($focus -eq "off") { return }
    $app = [Voice]::FrontWindow()   # selecting a tab pulls Windows Terminal forward
    try {
        $auto = [System.Windows.Automation.AutomationElement]
        $isTerminal = New-Object System.Windows.Automation.PropertyCondition($auto::ClassNameProperty, "CASCADIA_HOSTING_WINDOW_CLASS")
        $isTab = New-Object System.Windows.Automation.AndCondition(
            (New-Object System.Windows.Automation.PropertyCondition($auto::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)),
            (New-Object System.Windows.Automation.PropertyCondition($auto::NameProperty, $title)))
        foreach ($window in $auto::RootElement.FindAll("Children", $isTerminal)) {
            $tab = $window.FindFirst("Descendants", $isTab)
            if (-not $tab) { continue }
            if ($focus -eq "tab") { [void][Voice]::Guard($app) }
            $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
            if ($focus -eq "window") {
                $handle = [IntPtr]$window.Current.NativeWindowHandle
                if ([Voice]::IsIconic($handle)) { [void][Voice]::ShowWindowAsync($handle, 9) }   # restore
                [void][Voice]::SetForegroundWindow($handle)
                # Windows often refuses that from a background window; accessibility focus is allowed to.
                $window.SetFocus()
            }
            return
        }
        Write-Host "No Windows Terminal tab titled '$title'." -ForegroundColor Yellow
    } catch { Write-Host "Could not switch tabs: $_" -ForegroundColor Yellow }
}

function Send-Bridge($object) {
    $bridge.StandardInput.WriteLine(($object | ConvertTo-Json -Compress))
    $bridge.StandardInput.Flush()
}

# Load the tab-switching libraries now, so the first "switch to" is not slow.
if ($focus -ne "off") {
    try {
        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
        [void][System.Windows.Automation.AutomationElement]::RootElement.FindFirst("Children", [System.Windows.Automation.Condition]::TrueCondition)
    } catch { Write-Host "Tab switching is unavailable: $_" -ForegroundColor Yellow; $focus = "off" }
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
                    # A host too old to send its version is not newer.
                    if ($server -and $msg.version -and [version]$msg.version -gt [version]$version) {
                        Write-Host "The host has a newer version ($($msg.version)). Update with:" -ForegroundColor Yellow
                        Write-Host "  scp ${server}:claude-voice/claude-voice.ps1 `"$PSCommandPath`""
                    }
                    if ($TestWav) { Send-Bridge @{ type = "audio"; wav = [Convert]::ToBase64String([IO.File]::ReadAllBytes($TestWav)) } }
                }
                "heard" {
                    Show-Heard $msg.parts
                    Update-Waiting $msg.raw $msg.text
                    Write-Host "You: $(if ($msg.text) { $msg.text } else { '(nothing sent)' })" -ForegroundColor Cyan
                    if ($autosend -eq "off") { Say $msg.text }   # read back before you send
                }
                "say" {
                    if ($replyDone) { $lastReply.Clear(); $replyDone = $false }
                    $lastReply.Add($msg.text); Write-Host "Claude: $($msg.text)"
                    if ($recording) { $held.Add($msg.text) } else { Say $msg.text }
                }
                "alert" { Write-Host $msg.text -ForegroundColor Magenta; if ($recording) { $held.Add($msg.text) } else { Say $msg.text } }
                "focus" { Select-Tab $msg.text }
                "done" { $replyDone = $true; if ($TestWav) { return } }
                "error" {
                    Show-Heard $msg.parts
                    Write-Host $msg.text -ForegroundColor Yellow
                    Say $msg.text
                    if ($TestWav) { return }
                }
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
                # Send before the beep, which takes time. Under ~0.3 s is an accidental tap.
                if ($wav.Length -gt 10000) { Send-Bridge @{ type = "audio"; autosend = ($autosend -eq "on"); wav = [Convert]::ToBase64String($wav) } }
                [Console]::Beep(520, 90)
                foreach ($part in $held) { Say $part }
                $held.Clear()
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
