use anyhow::{Context, Result};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use std::{
    ffi::c_void,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, SetLastError, HWND, RECT},
    System::{
        Console::{
            AttachConsole, FreeConsole, GetConsoleSelectionInfo, CONSOLE_SELECTION_INFO,
            CONSOLE_SELECTION_NOT_EMPTY,
        },
        DataExchange::{
            CloseClipboard, CountClipboardFormats, EnumClipboardFormats, GetClipboardData,
            GetClipboardSequenceNumber, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindow,
            SetForegroundWindow,
        },
    },
};
pub struct ClipboardWatch;
impl ClipboardWatch {
    pub fn new() -> Result<Self> {
        Ok(Self)
    }
    pub fn stamp(&mut self) -> Result<u64> {
        let revision = unsafe { GetClipboardSequenceNumber() };
        anyhow::ensure!(revision != 0, "Clipboard sequence is unavailable");
        Ok(revision.into())
    }
}
pub fn clipboard_empty() -> Result<bool> {
    unsafe {
        anyhow::ensure!(
            OpenClipboard(std::ptr::null_mut()) != 0,
            "Cannot inspect clipboard formats"
        );
        SetLastError(0);
        let count = CountClipboardFormats();
        let error = GetLastError();
        CloseClipboard();
        anyhow::ensure!(count != 0 || error == 0, "Cannot count clipboard formats");
        Ok(count == 0)
    }
}
pub fn clipboard_prefix(limit: usize, _deadline: Instant) -> Result<Vec<u8>> {
    unsafe {
        anyhow::ensure!(
            OpenClipboard(std::ptr::null_mut()) != 0,
            "Cannot open clipboard"
        );
        let result = (|| {
            SetLastError(0);
            let format = EnumClipboardFormats(0);
            if format == 0 {
                anyhow::ensure!(GetLastError() == 0, "Cannot inspect clipboard formats");
                return Ok(Vec::new());
            }
            let handle = GetClipboardData(format);
            anyhow::ensure!(!handle.is_null(), "Cannot read clipboard format");
            let length = GlobalSize(handle);
            let pointer = GlobalLock(handle);
            anyhow::ensure!(!pointer.is_null(), "Clipboard format is not memory-backed");
            let mut prefix = format.to_le_bytes().to_vec();
            prefix.extend_from_slice(&length.to_le_bytes());
            prefix.extend_from_slice(std::slice::from_raw_parts(
                pointer.cast::<u8>(),
                length.min(limit),
            ));
            GlobalUnlock(handle);
            Ok(prefix)
        })();
        CloseClipboard();
        result
    }
}
#[derive(Clone)]
pub struct Source {
    id: isize,
    pid: u32,
    class: String,
    process: String,
    x: i32,
    y: i32,
}
pub fn active() -> Result<Source> {
    unsafe {
        let window = GetForegroundWindow();
        anyhow::ensure!(!window.is_null(), "No foreground window");
        let mut class = [0u16; 256];
        let length = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut name = [0u16; 32768];
        let mut length_name = name.len() as u32;
        let process = if !handle.is_null() {
            let success =
                QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut length_name);
            CloseHandle(handle);
            if success != 0 {
                String::from_utf16_lossy(&name[..length_name as usize])
                    .rsplit('\\')
                    .next()
                    .unwrap_or_default()
                    .into()
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut rect);
        Ok(Source {
            id: window as isize,
            pid,
            class: String::from_utf16_lossy(&class[..length as usize]),
            process,
            x: rect.left,
            y: rect.top,
        })
    }
}
pub fn same_source(source: &Source) -> Result<bool> {
    let current = active()?;
    Ok(current.id == source.id && current.pid == source.pid)
}
pub fn restore(source: &Source) -> Result<()> {
    unsafe {
        let window = source.id as *mut c_void as HWND;
        anyhow::ensure!(IsWindow(window) != 0, "Source window closed");
        SetForegroundWindow(window);
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        if same_source(source)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    anyhow::bail!("Windows denied foreground activation")
}
pub fn wait_modifiers() -> Result<()> {
    let start = Instant::now();
    loop {
        let down = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key| unsafe { GetAsyncKeyState(i32::from(*key)) < 0 });
        if !down {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Release shortcut modifiers and retry"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
pub fn key(source: &Source, paste: bool) -> Result<()> {
    let mut enigo = Enigo::new(&Settings::default()).context("Cannot simulate keyboard input")?;
    if source.class == "ConsoleWindowClass" {
        if paste {
            enigo.key(Key::Shift, Press)?;
            let result = enigo.key(Key::Insert, Click);
            enigo.key(Key::Shift, Release)?;
            result?;
        } else {
            let selected = unsafe {
                anyhow::ensure!(AttachConsole(source.pid) != 0, "Cannot inspect classic console selection. Use Windows Terminal or copy manually.");
                let mut selection: CONSOLE_SELECTION_INFO = std::mem::zeroed();
                let ok = GetConsoleSelectionInfo(&mut selection);
                FreeConsole();
                ok != 0 && selection.dwFlags & CONSOLE_SELECTION_NOT_EMPTY != 0
            };
            anyhow::ensure!(selected, "Select text in the classic console before capture; Enter is sent only in selection mode.");
            enigo.key(Key::Return, Click)?;
        }
        return Ok(());
    }
    let terminal =
        super::terminal(&source.process) || source.class == "CASCADIA_HOSTING_WINDOW_CLASS";
    enigo.key(Key::Control, Press)?;
    if terminal {
        enigo.key(Key::Shift, Press)?;
    }
    let result = enigo.key(Key::Other(if paste { 0x56 } else { 0x43 }), Click);
    if terminal {
        enigo.key(Key::Shift, Release)?;
    }
    enigo.key(Key::Control, Release)?;
    result?;
    Ok(())
}
pub fn position(source: &Source) -> (i32, i32) {
    (source.x, source.y)
}
pub fn overlay(_: Option<&Source>) -> Result<()> {
    Ok(())
}
