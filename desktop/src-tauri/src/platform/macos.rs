use anyhow::{Context, Result};
use core_foundation::{
    base::{CFEqual, CFRelease, CFTypeRef, TCFType},
    boolean::CFBoolean,
    dictionary::CFDictionary,
    string::CFString,
};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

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
    let result = enigo.key(Key::Unicode(if paste { 'v' } else { 'c' }), Click);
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
