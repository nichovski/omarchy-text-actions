use anyhow::{Context, Result};
use core_foundation::{
    base::{CFEqual, CFRelease, CFTypeRef, TCFType},
    boolean::CFBoolean,
    data::{CFDataGetBytePtr, CFDataGetLength, CFDataRef},
    dictionary::CFDictionary,
    string::CFString,
};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSRunningApplication, NSWorkspace,
};
use std::{
    ffi::c_ulong,
    sync::Arc,
    time::{Duration, Instant},
};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> CFTypeRef;
    #[link_name = "kTISPropertyUnicodeKeyLayoutData"]
    static UNICODE_LAYOUT_DATA: core_foundation::string::CFStringRef;
    fn TISGetInputSourceProperty(
        source: CFTypeRef,
        property: core_foundation::string::CFStringRef,
    ) -> CFTypeRef;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_state: *mut u32,
        capacity: c_ulong,
        length: *mut c_ulong,
        characters: *mut u16,
    ) -> i32;
    fn LMGetKbdType() -> u8;
}
fn find_keycode(letter: u16, mut translate: impl FnMut(u16) -> Option<u16>) -> Option<u16> {
    (0..128).find(|key| translate(*key) == Some(letter))
}
fn layout_keycode(source: CFTypeRef, letter: u16) -> Option<u16> {
    if source.is_null() {
        return None;
    }
    let data = unsafe { TISGetInputSourceProperty(source, UNICODE_LAYOUT_DATA) } as CFDataRef;
    let found = if data.is_null() || unsafe { CFDataGetLength(data) } == 0 {
        None
    } else {
        let bytes = unsafe { CFDataGetBytePtr(data) };
        let keyboard = u32::from(unsafe { LMGetKbdType() });
        const COMMAND_MODIFIER: u32 = 1;
        find_keycode(letter, |key| {
            let mut dead_state = 0;
            let mut length = 0;
            let mut characters = [0; 4];
            let status = unsafe {
                UCKeyTranslate(
                    bytes,
                    key,
                    0,
                    COMMAND_MODIFIER,
                    keyboard,
                    1,
                    &mut dead_state,
                    4,
                    &mut length,
                    characters.as_mut_ptr(),
                )
            };
            (status == 0 && length == 1).then_some(characters[0])
        })
    };
    unsafe {
        CFRelease(source);
    }
    found
}
fn shortcut_keycode(paste: bool) -> u16 {
    dispatch2::run_on_main(move |_| {
        let letter = u16::from(if paste { b'v' } else { b'c' });
        layout_keycode(unsafe { TISCopyCurrentKeyboardLayoutInputSource() }, letter)
            .or_else(|| {
                layout_keycode(
                    unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() },
                    letter,
                )
            })
            .unwrap_or(if paste { 9 } else { 8 })
    })
}

pub struct ClipboardWatch;
impl ClipboardWatch {
    pub fn new() -> Result<Self> {
        Ok(Self)
    }
    pub fn stamp(&mut self) -> Result<u64> {
        NSPasteboard::generalPasteboard()
            .changeCount()
            .try_into()
            .context("Cannot read pasteboard change count")
    }
}
pub fn clipboard_empty() -> Result<bool> {
    let pasteboard = NSPasteboard::generalPasteboard();
    let before = pasteboard.changeCount();
    let empty = pasteboard.types().is_none_or(|types| types.is_empty());
    anyhow::ensure!(
        before == pasteboard.changeCount(),
        "Pasteboard changed during empty check"
    );
    Ok(empty)
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: f64,
    y: f64,
}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef)
        -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        name: core_foundation::string::CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementPerformAction(
        element: CFTypeRef,
        action: core_foundation::string::CFStringRef,
    ) -> i32;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, result: *mut Point) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}
struct AccessibleWindow(usize);
impl Drop for AccessibleWindow {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.0 as CFTypeRef);
        }
    }
}
pub fn clipboard_prefix(limit: usize, _deadline: Instant) -> Result<Vec<u8>> {
    let board = NSPasteboard::generalPasteboard();
    let before = board.changeCount();
    let mut prefix = Vec::new();
    if let Some(types) = board.types() {
        if let Some(kind) = types.firstObject() {
            let data = board
                .dataForType(&kind)
                .context("Cannot read clipboard format")?;
            prefix.extend_from_slice(kind.to_string().as_bytes());
            prefix.push(0);
            prefix.extend_from_slice(&data.len().to_le_bytes());
            let start = prefix.len();
            let count = data.len().min(limit);
            prefix.resize(start + count, 0);
            if count != 0 {
                unsafe {
                    data.getBytes_length(
                        std::ptr::NonNull::new(prefix[start..].as_mut_ptr().cast()).unwrap(),
                        count,
                    );
                }
            }
        }
    }
    anyhow::ensure!(
        before == board.changeCount(),
        "Clipboard changed during probe"
    );
    Ok(prefix)
}
#[derive(Clone)]
pub struct Source {
    pid: i32,
    window: Option<Arc<AccessibleWindow>>,
    x: i32,
    y: i32,
}
fn accessibility() -> Result<()> {
    static PROMPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let prompt = !PROMPTED.swap(true, std::sync::atomic::Ordering::SeqCst);
    let options = CFDictionary::from_CFType_pairs(&[(
        CFString::new("AXTrustedCheckOptionPrompt").as_CFType(),
        CFBoolean::from(prompt).as_CFType(),
    )]);
    anyhow::ensure!(unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }, "Allow Text Actions in System Settings > Privacy & Security > Accessibility, then retry capture.");
    Ok(())
}
fn attribute(element: CFTypeRef, name: &str) -> Option<CFTypeRef> {
    let mut value = std::ptr::null();
    let name = CFString::new(name);
    let code =
        unsafe { AXUIElementCopyAttributeValue(element, name.as_concrete_TypeRef(), &mut value) };
    if code == 0 && !value.is_null() {
        Some(value)
    } else {
        None
    }
}
pub fn active() -> Result<Source> {
    accessibility()?;
    let application = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .context("No frontmost application")?;
    let pid = application.processIdentifier();
    let element = unsafe { AXUIElementCreateApplication(pid) };
    let window = attribute(element, "AXFocusedWindow");
    unsafe {
        CFRelease(element);
    }
    let mut point = Point::default();
    if let Some(position) = window.and_then(|window| attribute(window, "AXPosition")) {
        unsafe {
            AXValueGetValue(position, 1, &mut point);
            CFRelease(position);
        }
    }
    Ok(Source {
        pid,
        window: window.map(|window| Arc::new(AccessibleWindow(window as usize))),
        x: point.x as i32,
        y: point.y as i32,
    })
}
pub fn same_source(source: &Source) -> Result<bool> {
    let current = active()?;
    if current.pid != source.pid {
        return Ok(false);
    }
    Ok(match (&source.window, &current.window) {
        (Some(old), Some(new)) => unsafe { CFEqual(old.0 as CFTypeRef, new.0 as CFTypeRef) != 0 },
        (None, _) => true,
        _ => false,
    })
}
pub fn restore(source: &Source) -> Result<()> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(source.pid)
        .context("Source application closed")?;
    anyhow::ensure!(
        app.activateWithOptions(NSApplicationActivationOptions::empty()),
        "Cannot reactivate source application"
    );
    if let Some(window) = &source.window {
        let action = CFString::new("AXRaise");
        anyhow::ensure!(
            unsafe {
                AXUIElementPerformAction(window.0 as CFTypeRef, action.as_concrete_TypeRef())
            } == 0,
            "Cannot raise original source window"
        );
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        if same_source(source)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    anyhow::bail!("Cannot confirm original source window focus")
}
pub fn wait_modifiers() -> Result<()> {
    let start = Instant::now();
    while unsafe { CGEventSourceFlagsState(1) } & ((1 << 17) | (1 << 18) | (1 << 19) | (1 << 20))
        != 0
    {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Release shortcut modifiers and retry"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
pub fn key(_: &Source, paste: bool) -> Result<()> {
    accessibility()?;
    let mut enigo = Enigo::new(&Settings::default()).context("Cannot simulate keyboard input")?;
    enigo.key(Key::Meta, Press)?;
    let result = enigo.key(Key::Other(u32::from(shortcut_keycode(paste))), Click);
    enigo.key(Key::Meta, Release)?;
    result?;
    Ok(())
}
pub fn position(source: &Source) -> (i32, i32) {
    (source.x, source.y)
}
pub fn overlay(_: Option<&Source>) -> Result<()> {
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn dvorak_uses_the_key_that_produces_the_shortcut_letter() {
        let translate = |key| match key {
            8 => Some(u16::from(b'j')),
            9 => Some(u16::from(b'k')),
            7 => Some(u16::from(b'v')),
            34 => Some(u16::from(b'c')),
            _ => None,
        };
        assert_eq!(super::find_keycode(u16::from(b'c'), translate), Some(34));
        assert_eq!(super::find_keycode(u16::from(b'v'), translate), Some(7));
        assert_eq!(super::find_keycode(u16::from(b'c'), |_| None), None);
    }
}
