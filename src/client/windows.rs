//! Keys, microphone, voice and terminal tabs on Windows. Nothing to install.
use super::options::Focus;
use crate::wav;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND as ComWindow;
use windows::Win32::Media::Speech::{ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationSelectionItemPattern, TreeScope_Children, TreeScope_Descendants,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_SelectionItemPatternId,
    UIA_TabItemControlTypeId,
};
use windows::core::{BSTR, HSTRING, PCWSTR};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VkKeyScanW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TERMINAL_CLASS: &str = "CASCADIA_HOSTING_WINDOW_CLASS";

// --- keys -----------------------------------------------------------------------------------

/// A binding is a key or a combination: F8, Ctrl+1, Ctrl+Shift+V, Alt+XButton1. The key itself is last.
fn binding(text: &str) -> Result<Vec<i32>, String> {
    let mut parts: Vec<String> = text.split(['+', '-']).map(|p| p.trim().to_lowercase()).collect();
    let key = parts.pop().unwrap_or_default();
    let mut codes = Vec::new();
    for part in parts {
        codes.push(match part.as_str() {
            "ctrl" | "control" => 0x11,
            "shift" => 0x10,
            "alt" => 0x12,
            _ => return Err(format!("Bad key '{text}': use Ctrl, Shift or Alt before the key")),
        });
    }
    let function = key.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=24).contains(n));
    let named = match key.as_str() {
        "~" | "`" => 0xc0, // the key left of 1 on a US keyboard
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "insert" => 0x2d,
        "delete" => 0x2e,
        "space" => 0x20,
        "tab" => 0x09,
        "enter" => 0x0d,
        "escape" | "esc" => 0x1b,
        "backspace" => 0x08,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "capslock" => 0x14,
        "scroll" => 0x91,
        "pause" => 0x13,
        "printscreen" => 0x2c,
        "rcontrolkey" => 0xa3,
        "lcontrolkey" => 0xa2,
        "xbutton1" => 0x05,
        "xbutton2" => 0x06,
        "mbutton" => 0x04,
        _ => match function {
            Some(n) => 0x6f + n,
            None => {
                let mut chars = key.chars();
                match (chars.next(), chars.next()) {
                    // SAFETY: asks the keyboard layout which key types this character
                    (Some(c), None) => i32::from(unsafe { VkKeyScanW(c as u16) } & 0xff),
                    _ => return Err(format!("Bad key '{text}'")),
                }
            }
        },
    };
    codes.push(named);
    Ok(codes)
}

pub struct Keys([Vec<i32>; 3]);

impl Keys {
    pub fn new(names: [&String; 3]) -> Result<Self, String> {
        Ok(Self([binding(names[0])?, binding(names[1])?, binding(names[2])?]))
    }

    pub fn down(&mut self) -> [bool; 3] {
        // SAFETY: reads the state of one key
        let state = |code| unsafe { GetAsyncKeyState(code) } as u16;
        std::array::from_fn(|i| {
            let (key, modifiers) = self.0[i].split_last().expect("a binding has a key");
            // bit 0 means "pressed since the last check", so a quick tap isn't missed
            let down = state(*key) & 0x8001 != 0;
            down && modifiers.iter().all(|&m| state(m) & 0x8000 != 0)
        })
    }
}

// --- microphone -----------------------------------------------------------------------------

const BYTES: usize = 16_000 * 2 * 120; // two minutes

struct Recording {
    handle: HWAVEIN,
    header: Box<WAVEHDR>,
    buffer: Vec<u8>,
}

impl Recording {
    fn start() -> Result<Self, String> {
        let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: 16_000, nAvgBytesPerSec: 32_000,
                                    nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let mut buffer = vec![0u8; BYTES];
        let size = size_of::<WAVEHDR>() as u32;
        // SAFETY: the header and buffer are on the heap and outlive the recording (see stop)
        unsafe {
            let mut handle: HWAVEIN = std::mem::zeroed();
            let error = waveInOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL);
            if error != 0 {
                return Err(format!("No microphone (waveInOpen {error})"));
            }
            let mut header: Box<WAVEHDR> = Box::new(std::mem::zeroed());
            header.lpData = buffer.as_mut_ptr();
            header.dwBufferLength = BYTES as u32;
            waveInPrepareHeader(handle, &mut *header, size);
            waveInAddBuffer(handle, &mut *header, size);
            waveInStart(handle);
            Ok(Self { handle, header, buffer })
        }
    }

    fn stop(mut self) -> Vec<u8> {
        // SAFETY: the same header as in start; reset hands the buffer back
        unsafe {
            waveInReset(self.handle);
            waveInUnprepareHeader(self.handle, &mut *self.header, size_of::<WAVEHDR>() as u32);
            waveInClose(self.handle);
        }
        self.buffer.truncate(self.header.dwBytesRecorded as usize);
        self.buffer
    }
}

// --- beeps ----------------------------------------------------------------------------------

/// A short tone as a WAV file. The silence first gives sleeping speakers time to wake, which the
/// system's Beep does not, so it could go unheard.
fn tone(pitch: u32) -> Vec<u8> {
    let (lead, length) = (16_000_usize * 60 / 1000, 16_000_usize * 90 / 1000);
    let pcm: Vec<u8> = (0..lead + length).flat_map(|i| {
        let at = i.saturating_sub(lead) as f64;
        let fade = (at.min((lead + length - i) as f64) / 80.0).min(1.0); // 5 ms, so it does not click
        let value = (std::f64::consts::TAU * f64::from(pitch) * at / 16_000.0).sin() * fade * 9000.0;
        (value as i16).to_le_bytes()
    }).collect();
    wav::from_pcm(&pcm)
}

// --- terminal tabs --------------------------------------------------------------------------

fn is_terminal(window: HWND) -> bool {
    let mut name = [0u16; 256];
    // SAFETY: the buffer is as long as said
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&name[..length.max(0) as usize]) == TERMINAL_CLASS
}

/// For a short while, hand focus back to your application whenever Windows Terminal takes it.
/// Input is attached to the terminal's thread, never to your application's.
/// It runs on its own thread, so focus comes back while the tab selection is still running.
fn give_back(app: isize, how_long: Duration) {
    let app = app as HWND;
    if app.is_null() || is_terminal(app) {
        return; // you were in the terminal: stay there
    }
    let until = Instant::now() + how_long;
    while Instant::now() < until {
        // SAFETY: window and thread calls on handles Windows just gave us
        unsafe {
            let front = GetForegroundWindow();
            if front != app && (front.is_null() || is_terminal(front)) {
                let mine = GetCurrentThreadId();
                let theirs = if front.is_null() { 0 } else { GetWindowThreadProcessId(front, std::ptr::null_mut()) };
                if theirs != 0 {
                    AttachThreadInput(mine, theirs, 1);
                }
                SetForegroundWindow(app);
                if theirs != 0 {
                    AttachThreadInput(mine, theirs, 0);
                }
                if IsIconic(app) != 0 {
                    ShowWindowAsync(app, SW_RESTORE);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Select the Windows Terminal tab titled like the voice terminal ("2, build"). False if there is none.
fn select(automation: &IUIAutomation, title: &str, focus: Focus) -> windows::core::Result<bool> {
    // SAFETY: UI Automation calls on objects it returned
    unsafe {
        let app = GetForegroundWindow(); // selecting a tab pulls Windows Terminal forward
        let condition = |property, value: VARIANT| automation.CreatePropertyCondition(property, &value);
        let is_terminal = condition(UIA_ClassNamePropertyId, VARIANT::from(BSTR::from(TERMINAL_CLASS)))?;
        let is_tab = automation.CreateAndCondition(
            &condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_TabItemControlTypeId.0))?,
            &condition(UIA_NamePropertyId, VARIANT::from(BSTR::from(title)))?,
        )?;
        let windows = automation.GetRootElement()?.FindAll(TreeScope_Children, &is_terminal)?;
        for i in 0..windows.Length()? {
            let window = windows.GetElement(i)?;
            let Ok(tab) = window.FindFirst(TreeScope_Descendants, &is_tab) else { continue };
            if focus == Focus::Tab {
                let app = app as isize;
                std::thread::spawn(move || give_back(app, Duration::from_millis(800)));
            }
            tab.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.Select()?;
            if focus == Focus::Window {
                let handle: ComWindow = window.CurrentNativeWindowHandle()?;
                let handle = handle.0 as HWND;
                if IsIconic(handle) != 0 {
                    ShowWindowAsync(handle, SW_RESTORE);
                }
                SetForegroundWindow(handle);
                // Windows often refuses that from a background window; accessibility focus is allowed to.
                window.SetFocus()?;
            }
            return Ok(true);
        }
    }
    Ok(false)
}

// --- all of it ------------------------------------------------------------------------------

pub struct Desktop {
    voice: ISpVoice,
    automation: Option<IUIAutomation>,
    recording: Option<Recording>,
}

impl Desktop {
    pub fn new(rate: i32, volume: i32, focus: Focus) -> Result<Self, String> {
        // colours in the old console host need VT output switched on
        crate::console::colours();
        // SAFETY: standard COM start-up, on the thread that will use these objects
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|e| e.to_string())?;
            let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).map_err(|e| format!("No voice: {e}"))?;
            voice.SetRate(rate - 3).map_err(|e| e.to_string())?; // 5 is a little brisker than the Windows default
            voice.SetVolume((volume * 10) as u16).map_err(|e| e.to_string())?;
            let automation = match focus {
                Focus::Off => None,
                _ => CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)
                    .map_err(|e| println!("Tab switching is unavailable: {e}")).ok(),
            };
            Ok(Self { voice, automation, recording: None })
        }
    }

    /// Wake tab switching now, so the first "switch to" is not slow.
    pub fn prepare(&mut self) {
        if let Some(automation) = &self.automation {
            // SAFETY: as above
            unsafe {
                let _ = automation.GetRootElement()
                    .and_then(|root| root.FindFirst(TreeScope_Children, &automation.CreateTrueCondition()?));
            }
        }
    }
}

impl super::Desktop for Desktop {
    fn speak(&mut self, text: &str) {
        // SAFETY: SAPI copies the text before returning
        let _ = unsafe { self.voice.Speak(&HSTRING::from(text), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None) };
    }

    fn hush(&mut self) {
        // SAFETY: no text, only "drop what is queued"
        let _ = unsafe { self.voice.Speak(PCWSTR::null(), (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None) };
    }

    fn start_recording(&mut self) -> Result<(), String> {
        self.recording = Some(Recording::start()?);
        Ok(())
    }

    fn stop_recording(&mut self) -> Vec<u8> {
        self.recording.take().map(Recording::stop).unwrap_or_default()
    }

    fn beep(&mut self, pitch: u32) {
        let sound = tone(pitch);
        // SAFETY: the WAV stays in memory until PlaySound returns (it is synchronous)
        unsafe { PlaySoundW(sound.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
    }

    fn select_tab(&mut self, title: &str, focus: Focus) {
        let Some(automation) = self.automation.as_ref().filter(|_| focus != Focus::Off) else { return };
        match select(automation, title, focus) {
            Ok(true) => {}
            Ok(false) => println!("No Windows Terminal tab titled '{title}'."),
            Err(error) => println!("Could not switch tabs: {error}"),
        }
    }
}
