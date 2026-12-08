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
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use text_actions_core::input::Input;

pub fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

#[derive(Clone, PartialEq)]
enum Payload {
    Empty,
    Text(String),
    Image(Vec<u8>),
    Rgba {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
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
    fn read(&mut self, capped: bool) -> Result<Payload> {
        if wayland() {
            let types = command("wl-paste", &["--list-types"])?;
            let types = String::from_utf8_lossy(&types);
            if types
                .lines()
                .any(|t| t.starts_with("text/") || matches!(t, "UTF8_STRING" | "STRING" | "TEXT"))
            {
                let args = ["--no-newline", "--type", "text"];
                let bytes = if capped {
                    bounded_command(
                        "wl-paste",
                        &args,
                        text_actions_core::input::MAX_SELECTION_BYTES,
                    )?
                } else {
                    command("wl-paste", &args)?
                };
                return Ok(Payload::Text(String::from_utf8(bytes)?));
            }
            if types.lines().any(|t| t == "image/png") {
                let args = ["--type", "image/png"];
                let bytes = if capped {
                    bounded_command("wl-paste", &args, text_actions_core::input::MAX_IMAGE_BYTES)?
                } else {
                    command("wl-paste", &args)?
                };
                return Ok(Payload::Image(bytes));
            }
            return Ok(Payload::Empty);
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
        Ok(Payload::Empty)
    }
    fn write(&mut self, payload: &Payload) -> Result<()> {
        if wayland() {
            let (args, bytes) = match payload {
                Payload::Empty => (vec!["--clear"], &[][..]),
                Payload::Text(text) => {
                    (vec!["--type", "text/plain;charset=utf-8"], text.as_bytes())
                }
                Payload::Image(bytes) => (vec!["--type", "image/png"], bytes.as_slice()),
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
            Payload::Image(_) => anyhow::bail!("Unexpected native image format"),
        }
        Ok(())
    }
    pub fn capture(&mut self, reuse_source: bool) -> Result<Input> {
        if !reuse_source || self.source.is_none() {
            self.source = Some(os::active()?);
        }
        let source = self.source.as_ref().context("No source window")?.clone();
        os::restore(&source)?;
        os::wait_modifiers()?;
        let previous = self.read(false).unwrap_or(Payload::Empty);
        let capture = (|| {
            os::key(&source, false)?;
            let start = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(35));
                let current = self.read(true)?;
                if current != previous || start.elapsed() >= Duration::from_millis(700) {
                    return Ok::<_, anyhow::Error>(current);
                }
            }
        })();
        match capture {
            Ok(captured) => {
                // A second read avoids overwriting a clipboard update after our capture.
                if self.read(true).ok().as_ref() == Some(&captured) {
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
                            width <= 16000
                                && height <= 16000
                                && width.saturating_mul(height) <= 40_000_000,
                            "Screenshot dimensions exceed limits"
                        );
                        let image = image::RgbaImage::from_raw(
                            width.try_into()?,
                            height.try_into()?,
                            bytes,
                        )
                        .context("Invalid clipboard image")?;
                        let mut png = Cursor::new(Vec::new());
                        image.write_to(&mut png, image::ImageFormat::Png)?;
                        Input::png(png.get_ref())
                    }
                    Payload::Empty => Input::text(String::new()),
                }
            }
            Err(error) => {
                self.write(&previous)?;
                Err(error)
            }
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
pub fn bounded_command(program: &str, args: &[&str], max: usize) -> Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = vec![];
    child
        .stdout
        .take()
        .context("Missing output pipe")?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!("Command output exceeds limit");
    }
    anyhow::ensure!(child.wait()?.success(), "{program} failed");
    Ok(bytes)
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
    #[test]
    fn explicit_terminal_classes() {
        assert!(super::terminal("org.wezfurlong.wezterm"));
        assert!(super::terminal("WindowsTerminal.exe"));
        assert!(!super::terminal("Editor - terminal notes"));
    }
}
