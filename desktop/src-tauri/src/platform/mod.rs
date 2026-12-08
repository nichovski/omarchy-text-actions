#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(target_os = "windows")]
use windows as os;

use anyhow::{Context, Result};
pub use os::Source;
use std::{
    io::{Cursor, Write},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};
use text_actions_core::input::Input;

pub fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

#[derive(Clone, PartialEq)]
enum Payload {
    Unknown,
    Empty,
    Raw {
        bytes: Vec<u8>,
        mime: Option<String>,
    },
    Text(String),
    Image(Vec<u8>),
    Rgba {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
}
fn text_payload(bytes: Vec<u8>) -> Payload {
    match String::from_utf8(bytes) {
        Ok(text) => Payload::Text(text),
        Err(error) => Payload::Raw {
            bytes: error.into_bytes(),
            mime: Some("text/plain".into()),
        },
    }
}
fn read_wayland(mut paste: impl FnMut(&[&str]) -> Result<Output>) -> Result<Payload> {
    let types = paste(&["--list-types"])?;
    if !types.status.success() {
        return Ok(
            if String::from_utf8_lossy(&types.stderr).contains("Nothing is copied") {
                Payload::Empty
            } else {
                Payload::Unknown
            },
        );
    }
    let types = String::from_utf8_lossy(&types.stdout);
    let (args, image) = if types
        .lines()
        .any(|t| t.starts_with("text/") || matches!(t, "UTF8_STRING" | "STRING" | "TEXT"))
    {
        (vec!["--no-newline", "--type", "text"], false)
    } else if types.lines().any(|t| t == "image/png") {
        (vec!["--type", "image/png"], true)
    } else {
        let output = paste(&["--no-newline"])?;
        return Ok(if output.status.success() {
            Payload::Raw {
                bytes: output.stdout,
                mime: None,
            }
        } else {
            Payload::Unknown
        });
    };
    let output = paste(&args)?;
    anyhow::ensure!(output.status.success(), "Cannot read Wayland clipboard");
    Ok(if image {
        Payload::Image(output.stdout)
    } else {
        text_payload(output.stdout)
    })
}
fn restore_needed(previous: &Payload, captured: &Payload, current: &Payload) -> bool {
    !matches!(previous, Payload::Unknown)
        && !matches!(captured, Payload::Unknown)
        && previous != captured
        && current == captured
}
fn poll_clipboard(
    previous: &Payload,
    timeout: Duration,
    mut read: impl FnMut() -> Result<Payload>,
) -> Result<Payload> {
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(35));
        let current = read()?;
        if current != *previous || start.elapsed() >= timeout {
            return Ok(current);
        }
    }
}

#[derive(Default)]
pub struct Platform {
    clipboard: Option<arboard::Clipboard>,
    pub source: Option<Source>,
}
impl Platform {
    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        self.clipboard.as_mut().context("Clipboard unavailable")
    }
    fn read(&mut self) -> Result<Payload> {
        if wayland() {
            return read_wayland(|args| Ok(Command::new("wl-paste").args(args).output()?));
        }
        let clipboard = self.clipboard()?;
        if let Ok(text) = clipboard.get_text() {
            return Ok(Payload::Text(text));
        }
        if let Ok(image) = clipboard.get_image() {
            return Ok(Payload::Rgba {
                width: image.width,
                height: image.height,
                bytes: image.bytes.into_owned(),
            });
        }
        Ok(Payload::Unknown)
    }
    fn write(&mut self, payload: &Payload) -> Result<()> {
        if matches!(payload, Payload::Unknown) {
            return Ok(());
        }
        if wayland() {
            let (args, bytes) = match payload {
                Payload::Empty => (vec!["--clear"], &[][..]),
                Payload::Text(text) => {
                    (vec!["--type", "text/plain;charset=utf-8"], text.as_bytes())
                }
                Payload::Image(bytes) => (vec!["--type", "image/png"], bytes.as_slice()),
                Payload::Raw { bytes, mime } => (
                    match mime {
                        Some(mime) => vec!["--type", mime.as_str()],
                        None => vec![],
                    },
                    bytes.as_slice(),
                ),
                Payload::Unknown => return Ok(()),
                Payload::Rgba { .. } => anyhow::bail!("Unexpected Wayland image format"),
            };
            let mut child = Command::new("wl-copy")
                .args(args)
                .stdin(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            child
                .stdin
                .take()
                .context("Clipboard pipe unavailable")?
                .write_all(bytes)?;
            anyhow::ensure!(child.wait()?.success(), "Cannot write Wayland clipboard");
            return Ok(());
        }
        let clipboard = self.clipboard()?;
        match payload {
            Payload::Empty => clipboard.clear()?,
            Payload::Text(text) => clipboard.set_text(text.clone())?,
            Payload::Rgba {
                width,
                height,
                bytes,
            } => clipboard.set_image(arboard::ImageData {
                width: *width,
                height: *height,
                bytes: std::borrow::Cow::Borrowed(bytes),
            })?,
            Payload::Image(_) | Payload::Raw { .. } => {
                anyhow::bail!("Unexpected native image format")
            }
            Payload::Unknown => {}
        }
        Ok(())
    }
    pub fn capture(&mut self, reuse_source: bool) -> Result<Input> {
        if reuse_source && self.source.is_none() {
            return Input::text(String::new());
        }
        if !reuse_source {
            self.source = Some(os::active()?);
        }
        let source = self.source.as_ref().context("No source window")?.clone();
        os::restore(&source)?;
        os::wait_modifiers()?;
        let previous = self.read().unwrap_or(Payload::Unknown);
        os::key(&source, false)?;
        let captured = poll_clipboard(&previous, Duration::from_millis(700), || self.read())?;
        if restore_needed(
            &previous,
            &captured,
            &self.read().unwrap_or(Payload::Unknown),
        ) {
            self.write(&previous)?;
        }
        match captured {
            Payload::Text(text) => Input::text(text),
            Payload::Image(bytes) => Input::png(&bytes),
            Payload::Rgba {
                width,
                height,
                bytes,
            } => {
                anyhow::ensure!(
                    width <= 16000 && height <= 16000 && width.saturating_mul(height) <= 40_000_000,
                    "Screenshot dimensions exceed limits"
                );
                let image =
                    image::RgbaImage::from_raw(width.try_into()?, height.try_into()?, bytes)
                        .context("Invalid clipboard image")?;
                let mut png = Cursor::new(Vec::new());
                image.write_to(&mut png, image::ImageFormat::Png)?;
                Input::png(png.get_ref())
            }
            Payload::Empty | Payload::Unknown | Payload::Raw { .. } => Input::text(String::new()),
        }
    }
    pub fn output(&mut self, text: &str, replace: bool) -> Result<()> {
        self.write(&Payload::Text(text.into()))?;
        if replace {
            let source = self
                .source
                .as_ref()
                .context("Result copied. No source window to replace in.")?;
            os::restore(source)
                .context("Result copied. Cannot focus the original window; paste manually.")?;
            os::wait_modifiers()?;
            anyhow::ensure!(
                os::same_source(source)?,
                "Result copied. Original window is not active; paste manually."
            );
            os::key(source, true)?;
        }
        Ok(())
    }
}
pub fn overlay(source: Option<&Source>) -> Result<()> {
    os::overlay(source)
}
pub fn source_position(source: &Source) -> (i32, i32) {
    os::position(source)
}
pub fn command(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .with_context(|| format!("Cannot run {program}"))?;
    anyhow::ensure!(output.status.success(), "{program} failed");
    Ok(output.stdout)
}
#[cfg(any(target_os = "linux", target_os = "windows", test))]
pub fn terminal(class: &str) -> bool {
    matches!(
        class.to_lowercase().as_str(),
        "alacritty"
            | "foot"
            | "kitty"
            | "ghostty"
            | "com.mitchellh.ghostty"
            | "wezterm"
            | "org.wezfurlong.wezterm"
            | "xterm"
            | "st"
            | "st-256color"
            | "gnome-terminal"
            | "org.gnome.terminal"
            | "konsole"
            | "tmux"
            | "zellij"
            | "windowsterminal.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "mintty.exe"
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn output(success: bool, stdout: &[u8], stderr: &[u8]) -> Output {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        #[cfg(windows)]
        use std::os::windows::process::ExitStatusExt;
        Output {
            status: std::process::ExitStatus::from_raw(if success { 0 } else { 1 }),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }
    #[test]
    fn empty_wayland_clipboard_is_observed_without_error() {
        let payload = read_wayland(|_| Ok(output(false, b"", b"Nothing is copied"))).unwrap();
        assert!(payload == Payload::Empty);
        let payload =
            read_wayland(|_| Ok(output(false, b"", b"Cannot connect to display"))).unwrap();
        assert!(payload == Payload::Unknown);
    }
    #[test]
    fn empty_clipboard_poll_waits_for_a_delayed_copy() {
        let mut reads = 0;
        let payload = poll_clipboard(&Payload::Empty, Duration::from_secs(1), || {
            reads += 1;
            Ok(if reads < 3 {
                Payload::Empty
            } else {
                Payload::Text("selection".into())
            })
        })
        .unwrap();
        assert_eq!(reads, 3);
        assert!(payload == Payload::Text("selection".into()));
        assert!(
            poll_clipboard(&Payload::Empty, Duration::ZERO, || Ok(Payload::Empty)).unwrap()
                == Payload::Empty
        );
    }
    #[test]
    fn unknown_unchanged_and_newer_clipboards_are_not_restored() {
        let text = Payload::Text("selection".into());
        assert!(!restore_needed(&Payload::Unknown, &text, &text));
        assert!(!restore_needed(
            &Payload::Empty,
            &Payload::Unknown,
            &Payload::Unknown
        ));
        assert!(!restore_needed(
            &Payload::Empty,
            &Payload::Empty,
            &Payload::Empty
        ));
        assert!(!restore_needed(&text, &text, &text));
        assert!(!restore_needed(
            &Payload::Empty,
            &text,
            &Payload::Text("newer copy".into())
        ));
        assert!(restore_needed(&Payload::Empty, &text, &text));
    }
    #[test]
    fn unsupported_wayland_types_and_invalid_utf8_keep_raw_bytes() {
        let raw = read_wayland(|args| {
            Ok(if args == ["--list-types"] {
                output(true, b"image/jpeg\n", b"")
            } else {
                assert_eq!(args, ["--no-newline"]);
                output(true, &[0xff, 0xd8, 0xff], b"")
            })
        })
        .unwrap();
        assert!(
            raw == Payload::Raw {
                bytes: vec![0xff, 0xd8, 0xff],
                mime: None
            }
        );
        assert!(!restore_needed(&raw, &raw, &raw));
        let invalid = text_payload(vec![0xff, 0xfe]);
        assert!(
            invalid
                == Payload::Raw {
                    bytes: vec![0xff, 0xfe],
                    mime: Some("text/plain".into())
                }
        );
    }
    #[test]
    fn large_previous_text_is_not_capped_while_polling() {
        let previous = Payload::Text("p".repeat(300_000));
        let mut reads = 0;
        let selected = poll_clipboard(&previous, Duration::from_secs(1), || {
            reads += 1;
            Ok(if reads == 1 {
                previous.clone()
            } else {
                Payload::Text("selected".into())
            })
        })
        .unwrap();
        assert_eq!(reads, 2);
        assert!(restore_needed(&previous, &selected, &selected));
        assert!(matches!(previous, Payload::Text(text) if text.len() == 300_000));
    }
    #[test]
    fn tray_without_a_source_opens_without_capture() {
        let mut platform = Platform::default();
        assert_eq!(platform.capture(true).unwrap(), Input::Text(String::new()));
        assert!(platform.source.is_none());
        assert!(platform.clipboard.is_none());
    }
    #[test]
    fn explicit_terminal_classes() {
        assert!(super::terminal("org.wezfurlong.wezterm"));
        assert!(super::terminal("WindowsTerminal.exe"));
        assert!(!super::terminal("Editor - terminal notes"));
    }
}
