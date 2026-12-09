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
    io::{Cursor, Read, Write},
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
const PROBE_BYTES: usize = 4096;
fn read_prefix(reader: impl Read) -> Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    reader
        .take(PROBE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > PROBE_BYTES;
    bytes.truncate(PROBE_BYTES);
    Ok((bytes, truncated))
}
struct PasteOutput {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
impl From<Output> for PasteOutput {
    fn from(output: Output) -> Self {
        Self {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        }
    }
}
#[derive(Clone, PartialEq)]
enum Stamp {
    Unknown,
    Sequence(u64),
    Wayland(Payload),
    Prefix(Vec<u8>),
}
fn probe_command(command: &mut Command, deadline: Instant) -> Result<PasteOutput> {
    anyhow::ensure!(Instant::now() < deadline, "Clipboard probe timed out");
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .context("Clipboard output pipe unavailable")?;
    let stderr = child
        .stderr
        .take()
        .context("Clipboard error pipe unavailable")?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let errors = sender.clone();
    std::thread::spawn(move || {
        let _ = sender.send((true, read_prefix(stdout)));
    });
    std::thread::spawn(move || {
        let _ = errors.send((false, read_prefix(stderr)));
    });
    let result = (|| {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut truncated = false;
        for _ in 0..2 {
            let (is_output, bytes) = receiver
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("Clipboard probe timed out")?;
            let (bytes, capped) = bytes?;
            if is_output {
                stdout = bytes;
                truncated = capped;
            } else {
                stderr = bytes;
            }
            if capped {
                let _ = child.kill();
            }
        }
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(PasteOutput {
                    success: truncated || status.success(),
                    stdout,
                    stderr,
                });
            }
            anyhow::ensure!(Instant::now() < deadline, "Clipboard probe timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
fn stamp_or_prefix(stamp: Stamp, prefix: impl FnOnce() -> Result<Vec<u8>>) -> Stamp {
    if matches!(stamp, Stamp::Unknown) {
        prefix().map(Stamp::Prefix).unwrap_or(Stamp::Unknown)
    } else {
        stamp
    }
}
fn clipboard_stamp(watch: &mut Option<os::ClipboardWatch>, deadline: Instant) -> Stamp {
    if wayland() {
        match read_wayland(|args| probe_command(Command::new("wl-paste").args(args), deadline)) {
            Ok(Payload::Unknown) | Err(_) => Stamp::Unknown,
            Ok(payload) => Stamp::Wayland(payload),
        }
    } else {
        let stamp = watch
            .as_mut()
            .and_then(|watch| watch.stamp().ok())
            .map(Stamp::Sequence)
            .unwrap_or(Stamp::Unknown);
        stamp_or_prefix(stamp, || os::clipboard_prefix(PROBE_BYTES, deadline))
    }
}
fn probe_deadline() -> Instant {
    Instant::now() + Duration::from_millis(250)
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
fn read_wayland(mut paste: impl FnMut(&[&str]) -> Result<PasteOutput>) -> Result<Payload> {
    let types = paste(&["--list-types"])?;
    if !types.success {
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
        return Ok(if output.success {
            Payload::Raw {
                bytes: output.stdout,
                mime: None,
            }
        } else {
            Payload::Unknown
        });
    };
    let output = paste(&args)?;
    anyhow::ensure!(output.success, "Cannot read Wayland clipboard");
    Ok(if image {
        Payload::Image(output.stdout)
    } else {
        text_payload(output.stdout)
    })
}
fn restore_needed(
    previous: &Payload,
    captured: &Payload,
    captured_stamp: &Stamp,
    current: &Stamp,
) -> bool {
    !matches!(previous, Payload::Unknown)
        && !matches!(captured, Payload::Unknown)
        && previous != captured
        && !matches!(captured_stamp, Stamp::Unknown)
        && current == captured_stamp
}
fn poll_clipboard(
    previous: &Stamp,
    timeout: Duration,
    mut read: impl FnMut(Instant) -> Result<Stamp>,
) -> Result<Stamp> {
    let deadline = Instant::now() + timeout;
    loop {
        std::thread::sleep(
            Duration::from_millis(35).min(deadline.saturating_duration_since(Instant::now())),
        );
        let current = read(deadline.min(probe_deadline()))?;
        let changed = current != *previous && current != Stamp::Unknown;
        if changed || Instant::now() >= deadline {
            return Ok(current);
        }
    }
}
fn captured_payload(
    previous: &Stamp,
    timeout: Duration,
    mut probe: impl FnMut(Instant) -> Result<Stamp>,
    read: impl FnOnce() -> Result<Payload>,
) -> Result<(Payload, Stamp)> {
    let before = poll_clipboard(previous, timeout, &mut probe)?;
    let payload = read()?;
    let after = probe(probe_deadline())?;
    Ok((
        payload,
        if before == after {
            after
        } else {
            Stamp::Unknown
        },
    ))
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
            return read_wayland(|args| Ok(Command::new("wl-paste").args(args).output()?.into()));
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
        Ok(if os::clipboard_empty().unwrap_or(false) {
            Payload::Empty
        } else {
            Payload::Unknown
        })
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
        let mut watch = if wayland() {
            None
        } else {
            os::ClipboardWatch::new().ok()
        };
        let before_snapshot = clipboard_stamp(&mut watch, probe_deadline());
        let mut previous = self.read().unwrap_or(Payload::Unknown);
        let previous_stamp = clipboard_stamp(&mut watch, probe_deadline());
        if before_snapshot != previous_stamp {
            previous = Payload::Unknown;
        }
        os::key(&source, false)?;
        let (captured, captured_stamp) = captured_payload(
            &previous_stamp,
            Duration::from_millis(700),
            |deadline| Ok(clipboard_stamp(&mut watch, deadline)),
            || self.read(),
        )?;
        if restore_needed(
            &previous,
            &captured,
            &captured_stamp,
            &clipboard_stamp(&mut watch, probe_deadline()),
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
#[cfg(target_os = "linux")]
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
    #[test]
    fn comparison_prefix_is_bounded_even_for_large_clipboards() {
        let mut reader = Cursor::new(vec![b'x'; 1_000_000]);
        let (prefix, truncated) = read_prefix(&mut reader).unwrap();
        assert_eq!(prefix.len(), PROBE_BYTES);
        assert!(truncated);
        assert_eq!(reader.position(), PROBE_BYTES as u64 + 1);
    }
    fn output(success: bool, stdout: &[u8], stderr: &[u8]) -> PasteOutput {
        PasteOutput {
            success,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }
    #[test]
    fn unavailable_markers_fall_back_to_payload_prefix_and_stop_polling() {
        let previous = stamp_or_prefix(Stamp::Unknown, || Ok(b"previous".to_vec()));
        let mut probes = 0;
        let stamp = poll_clipboard(&previous, Duration::from_secs(1), |_| {
            probes += 1;
            Ok(stamp_or_prefix(
                Stamp::Unknown,
                || Ok(b"selection".to_vec()),
            ))
        })
        .unwrap();
        assert_eq!(probes, 1);
        assert!(stamp == Stamp::Prefix(b"selection".to_vec()));
        assert!(
            stamp_or_prefix(Stamp::Sequence(1), || panic!("unnecessary payload probe"))
                == Stamp::Sequence(1)
        );
        assert!(stamp_or_prefix(Stamp::Unknown, || anyhow::bail!("unavailable")) == Stamp::Unknown);
    }
    #[cfg(unix)]
    #[test]
    fn stalled_probe_is_killed_at_deadline() {
        let start = Instant::now();
        let result = probe_command(
            Command::new("sh").args(["-c", "exec sleep 5"]),
            start + Duration::from_millis(50),
        );
        assert!(result.err().unwrap().to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
    #[cfg(unix)]
    #[test]
    fn large_probe_output_is_capped_and_child_is_reaped() {
        let output = probe_command(
            Command::new("sh").args(["-c", "exec head -c 1000000 /dev/zero"]),
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
        assert!(output.success);
        assert_eq!(output.stdout.len(), PROBE_BYTES);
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
    fn unknown_probe_in_the_middle_of_polling_is_not_a_change() {
        let mut reads = 0;
        let stamp = poll_clipboard(
            &Stamp::Wayland(Payload::Empty),
            Duration::from_secs(1),
            |_| {
                reads += 1;
                Ok(match reads {
                    1 => Stamp::Unknown,
                    2 => Stamp::Wayland(Payload::Empty),
                    _ => Stamp::Wayland(Payload::Text("selection".into())),
                })
            },
        )
        .unwrap();
        assert_eq!(reads, 3);
        assert!(stamp == Stamp::Wayland(Payload::Text("selection".into())));
        let stamp = poll_clipboard(
            &Stamp::Wayland(Payload::Empty),
            Duration::from_millis(100),
            |_| Ok(Stamp::Unknown),
        )
        .unwrap();
        assert!(stamp == Stamp::Unknown);
    }
    #[test]
    fn empty_clipboard_poll_waits_for_a_delayed_copy() {
        let mut reads = 0;
        let payload = poll_clipboard(
            &Stamp::Wayland(Payload::Empty),
            Duration::from_secs(1),
            |_| {
                reads += 1;
                Ok(if reads < 3 {
                    Stamp::Wayland(Payload::Empty)
                } else {
                    Stamp::Wayland(Payload::Text("selection".into()))
                })
            },
        )
        .unwrap();
        assert_eq!(reads, 3);
        assert!(payload == Stamp::Wayland(Payload::Text("selection".into())));
        assert!(
            poll_clipboard(&Stamp::Wayland(Payload::Empty), Duration::ZERO, |_| Ok(
                Stamp::Wayland(Payload::Empty)
            ))
            .unwrap()
                == Stamp::Wayland(Payload::Empty)
        );
    }
    #[test]
    fn unknown_unchanged_and_newer_clipboards_are_not_restored() {
        let text = Payload::Text("selection".into());
        let stamp = Stamp::Sequence(1);
        assert!(!restore_needed(&Payload::Unknown, &text, &stamp, &stamp));
        assert!(!restore_needed(
            &Payload::Empty,
            &Payload::Unknown,
            &Stamp::Unknown,
            &Stamp::Unknown
        ));
        assert!(!restore_needed(
            &Payload::Empty,
            &Payload::Empty,
            &stamp,
            &stamp
        ));
        assert!(!restore_needed(&text, &text, &stamp, &stamp));
        assert!(!restore_needed(
            &Payload::Empty,
            &text,
            &stamp,
            &Stamp::Sequence(2)
        ));
        assert!(restore_needed(&Payload::Empty, &text, &stamp, &stamp));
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
        assert!(!restore_needed(
            &raw,
            &raw,
            &Stamp::Sequence(1),
            &Stamp::Sequence(1)
        ));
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
    fn polling_reads_the_final_payload_only_once() {
        let previous = Payload::Text("p".repeat(300_000));
        let mut reads = 0;
        let mut full_reads = 0;
        let (selected, stamp) = captured_payload(
            &Stamp::Sequence(1),
            Duration::from_secs(1),
            |_| {
                reads += 1;
                Ok(Stamp::Sequence(if reads == 1 { 1 } else { 2 }))
            },
            || {
                full_reads += 1;
                Ok(Payload::Text("selected".into()))
            },
        )
        .unwrap();
        assert_eq!(reads, 3);
        assert_eq!(full_reads, 1);
        assert!(restore_needed(
            &previous,
            &selected,
            &stamp,
            &Stamp::Sequence(2)
        ));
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
