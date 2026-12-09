use super::{command, terminal, wayland};
use anyhow::{Context, Result};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use serde_json::Value;
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    protocol::xfixes::{ConnectionExt as _, SelectionEventMask},
    protocol::xproto::{ConnectionExt, InputFocus},
    rust_connection::RustConnection,
};

pub struct ClipboardWatch {
    connection: RustConnection,
    window: u32,
    revision: u64,
}
impl ClipboardWatch {
    pub fn new() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None)?;
        connection.xfixes_query_version(5, 0)?.reply()?;
        let window = connection.generate_id()?;
        connection
            .create_window(
                0,
                window,
                connection.setup().roots[screen].root,
                0,
                0,
                1,
                1,
                0,
                x11rb::protocol::xproto::WindowClass::INPUT_ONLY,
                0,
                &x11rb::protocol::xproto::CreateWindowAux::default(),
            )?
            .check()?;
        let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
        connection
            .xfixes_select_selection_input(
                window,
                clipboard,
                SelectionEventMask::SET_SELECTION_OWNER
                    | SelectionEventMask::SELECTION_WINDOW_DESTROY
                    | SelectionEventMask::SELECTION_CLIENT_CLOSE,
            )?
            .check()?;
        Ok(Self {
            connection,
            window,
            revision: 0,
        })
    }
    pub fn stamp(&mut self) -> Result<u64> {
        self.connection.get_input_focus()?.reply()?;
        while let Some(event) = self.connection.poll_for_event()? {
            if matches!(event, x11rb::protocol::Event::XfixesSelectionNotify(_)) {
                self.revision = self.revision.wrapping_add(1);
            }
        }
        Ok(self.revision)
    }
}
impl Drop for ClipboardWatch {
    fn drop(&mut self) {
        let _ = self.connection.destroy_window(self.window);
        let _ = self.connection.flush();
    }
}
pub fn clipboard_empty() -> Result<bool> {
    let (connection, _) = x11rb::connect(None)?;
    let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    let owner = connection.get_selection_owner(clipboard)?.reply()?.owner;
    Ok(owner == x11rb::NONE)
}

pub fn clipboard_prefix(limit: usize, deadline: Instant) -> Result<Vec<u8>> {
    let (connection, screen) = x11rb::connect(None)?;
    let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    if connection.get_selection_owner(clipboard)?.reply()?.owner == x11rb::NONE {
        return Ok(Vec::new());
    }
    let window = connection.generate_id()?;
    connection
        .create_window(
            0,
            window,
            connection.setup().roots[screen].root,
            0,
            0,
            1,
            1,
            0,
            x11rb::protocol::xproto::WindowClass::INPUT_ONLY,
            0,
            &x11rb::protocol::xproto::CreateWindowAux::default(),
        )?
        .check()?;
    for name in [b"UTF8_STRING".as_slice(), b"image/png".as_slice()] {
        let target = connection.intern_atom(false, name)?.reply()?.atom;
        connection.convert_selection(window, clipboard, target, target, x11rb::CURRENT_TIME)?;
        connection.flush()?;
        loop {
            anyhow::ensure!(Instant::now() < deadline, "Clipboard probe timed out");
            if let Some(x11rb::protocol::Event::SelectionNotify(event)) =
                connection.poll_for_event()?
            {
                if event.property == x11rb::NONE {
                    break;
                }
                let data = connection
                    .get_property(
                        false,
                        window,
                        target,
                        x11rb::protocol::xproto::AtomEnum::ANY,
                        0,
                        limit.div_ceil(4) as u32,
                    )?
                    .reply()?;
                let incr = connection.intern_atom(false, b"INCR")?.reply()?.atom;
                anyhow::ensure!(
                    data.type_ != incr,
                    "Incremental clipboard probe unavailable"
                );
                let mut prefix = target.to_le_bytes().to_vec();
                let length = data.value.len() as u64 + u64::from(data.bytes_after);
                prefix.extend_from_slice(&length.to_le_bytes());
                prefix.extend_from_slice(&data.value[..data.value.len().min(limit)]);
                return Ok(prefix);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    anyhow::bail!("Clipboard has no comparable text or image format")
}
#[derive(Clone)]
pub struct Source {
    pub id: String,
    class: String,
    x: i32,
    y: i32,
    monitor: Option<i64>,
}
/// Hyprland with a Lua config (0.57+) rejects the classic `dispatch name args`
/// form, so the Lua expression is sent when the classic form fails. The form
/// that worked first is used from then on.
static HYPR_LUA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
fn hypr_dispatch(classic: &[&str], lua: &str) -> Result<()> {
    let mut args = vec!["dispatch"];
    args.extend_from_slice(classic);
    let classic_call = || command("hyprctl", &args).map(drop);
    let lua_call = || command("hyprctl", &["dispatch", lua]).map(drop);
    match HYPR_LUA.get() {
        Some(true) => return lua_call(),
        Some(false) => return classic_call(),
        None => {}
    }
    match classic_call() {
        Ok(()) => {
            let _ = HYPR_LUA.set(false);
            Ok(())
        }
        Err(classic) => {
            lua_call().map_err(|lua| {
                anyhow::anyhow!("hyprctl dispatch failed (classic: {classic}; Lua: {lua})")
            })?;
            let _ = HYPR_LUA.set(true);
            Ok(())
        }
    }
}
fn lua_window(address: &str) -> String {
    format!("window = \"address:{address}\"")
}
fn hypr_active() -> Result<Value> {
    Ok(serde_json::from_slice(&command(
        "hyprctl",
        &["activewindow", "-j"],
    )?)?)
}
pub fn active() -> Result<Source> {
    if wayland() {
        anyhow::ensure!(
            std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
            "Selection capture requires Hyprland on Wayland"
        );
        let value = hypr_active()?;
        let id = value["address"]
            .as_str()
            .filter(|s| *s != "0x0" && !s.is_empty())
            .context("No active source window")?
            .into();
        return Ok(Source {
            id,
            monitor: value["monitor"].as_i64(),
            class: value["class"].as_str().unwrap_or_default().into(),
            x: value["at"][0].as_i64().unwrap_or_default() as i32,
            y: value["at"][1].as_i64().unwrap_or_default() as i32,
        });
    }
    let (conn, screen) = x11rb::connect(None)?;
    let atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
        .reply()?
        .atom;
    let property = conn
        .get_property(
            false,
            conn.setup().roots[screen].root,
            atom,
            x11rb::protocol::xproto::AtomEnum::WINDOW,
            0,
            1,
        )?
        .reply()?;
    let id = property
        .value32()
        .and_then(|mut v| v.next())
        .filter(|id| *id != 0)
        .context("No active source window")?;
    let class = conn
        .get_property(
            false,
            id,
            x11rb::protocol::xproto::AtomEnum::WM_CLASS,
            x11rb::protocol::xproto::AtomEnum::STRING,
            0,
            1024,
        )?
        .reply()?;
    let class = String::from_utf8_lossy(&class.value)
        .split('\0')
        .rfind(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string();
    let coords = conn
        .translate_coordinates(id, conn.setup().roots[screen].root, 0, 0)?
        .reply()?;
    Ok(Source {
        id: id.to_string(),
        monitor: None,
        class,
        x: coords.dst_x.into(),
        y: coords.dst_y.into(),
    })
}
pub fn same_source(source: &Source) -> Result<bool> {
    let current = active()?;
    Ok(current.id == source.id && current.class == source.class)
}
pub fn restore(source: &Source) -> Result<()> {
    if wayland() {
        hypr_dispatch(
            &["focuswindow", &format!("address:{}", source.id)],
            &format!("hl.dsp.focus({{ {} }})", lua_window(&source.id)),
        )?;
    } else {
        let (conn, screen) = x11rb::connect(None)?;
        let id: u32 = source.id.parse()?;
        let atom = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        let event = x11rb::protocol::xproto::ClientMessageEvent::new(32, id, atom, [2, 0, 0, 0, 0]);
        conn.send_event(
            false,
            conn.setup().roots[screen].root,
            x11rb::protocol::xproto::EventMask::SUBSTRUCTURE_REDIRECT
                | x11rb::protocol::xproto::EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )?;
        conn.set_input_focus(InputFocus::PARENT, id, x11rb::CURRENT_TIME)?;
        conn.flush()?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        if same_source(source)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    anyhow::bail!("Cannot confirm original window focus")
}
pub fn wait_modifiers() -> Result<()> {
    if wayland() {
        std::thread::sleep(Duration::from_millis(250));
        return Ok(());
    }
    let (conn, screen) = x11rb::connect(None).context("Cannot check released X11 modifiers")?;
    let start = Instant::now();
    loop {
        let state = conn
            .query_pointer(conn.setup().roots[screen].root)?
            .reply()?
            .mask;
        let modifiers = x11rb::protocol::xproto::KeyButMask::SHIFT
            | x11rb::protocol::xproto::KeyButMask::CONTROL
            | x11rb::protocol::xproto::KeyButMask::MOD1
            | x11rb::protocol::xproto::KeyButMask::MOD4;
        if u16::from(state) & u16::from(modifiers) == 0 {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Release the shortcut modifiers and retry"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
pub fn key(source: &Source, paste: bool) -> Result<()> {
    let key = if paste { "v" } else { "c" };
    if wayland() {
        let mut args = vec!["-M", "ctrl"];
        if terminal(&source.class) {
            args.extend(["-M", "shift"]);
        }
        args.extend(["-k", key]);
        if terminal(&source.class) {
            args.extend(["-m", "shift"]);
        }
        args.extend(["-m", "ctrl"]);
        command("wtype", &args)?;
    } else {
        let (conn, _) = x11rb::connect(None)?;
        let setup = conn.setup();
        let mapping = conn
            .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)?
            .reply()?;
        let code = shortcut_keycode(
            setup.min_keycode,
            mapping.keysyms_per_keycode,
            &mapping.keysyms,
            if paste { 'v' } else { 'c' },
        )
        .context("Copy/paste key is unavailable in the X11 keyboard map")?;
        let mut enigo = Enigo::new(&Settings::default())?;
        enigo.key(Key::Control, Press)?;
        if terminal(&source.class) {
            enigo.key(Key::Shift, Press)?;
        }
        let result = enigo.raw(code.into(), Click);
        if terminal(&source.class) {
            enigo.key(Key::Shift, Release)?;
        }
        enigo.key(Key::Control, Release)?;
        result?;
    }
    Ok(())
}
fn shortcut_keycode(first: u8, per_keycode: u8, keysyms: &[u32], key: char) -> Option<u8> {
    if per_keycode == 0 {
        return None;
    }
    keysyms
        .chunks(usize::from(per_keycode))
        .position(|symbols| symbols.contains(&u32::from(key)))
        .and_then(|index| u8::try_from(index).ok())
        .and_then(|index| first.checked_add(index))
}
pub fn position(source: &Source) -> (i32, i32) {
    (source.x, source.y)
}
pub fn overlay(source: Option<&Source>) -> Result<()> {
    if wayland() {
        let pid = i64::from(std::process::id());
        let start = Instant::now();
        let address = loop {
            let clients: Vec<Value> =
                serde_json::from_slice(&command("hyprctl", &["clients", "-j"])?)?;
            if let Some(address) = clients
                .iter()
                .find(|c| c["pid"].as_i64() == Some(pid))
                .and_then(|c| c["address"].as_str())
            {
                break address.to_string();
            }
            anyhow::ensure!(
                start.elapsed() < Duration::from_millis(700),
                "Overlay window not yet mapped"
            );
            std::thread::sleep(Duration::from_millis(25));
        };
        let window = lua_window(&address);
        hypr_dispatch(
            &["setfloating", &format!("address:{address}")],
            &format!("hl.dsp.window.float({{ action = \"on\", {window} }})"),
        )?;
        let monitors: Vec<Value> =
            serde_json::from_slice(&command("hyprctl", &["monitors", "-j"])?)?;
        let monitor =
            monitors
                .iter()
                .find(|monitor| match source.and_then(|source| source.monitor) {
                    Some(id) => monitor["id"].as_i64() == Some(id),
                    None => monitor["focused"].as_bool().unwrap_or(false),
                });
        if let Some(monitor) = monitor {
            let scale = monitor["scale"]
                .as_f64()
                .filter(|scale| *scale > 0.0)
                .unwrap_or(1.0);
            let mut width = monitor["width"].as_f64().unwrap_or(640.0);
            let mut height = monitor["height"].as_f64().unwrap_or(560.0);
            if monitor["transform"].as_u64().unwrap_or(0) % 2 == 1 {
                std::mem::swap(&mut width, &mut height);
            }
            let width = (width / scale) as i64;
            let height = (height / scale) as i64;
            let w = width.min(640);
            let h = height.min(560);
            let x = monitor["x"].as_i64().unwrap_or(0) + (width - w) / 2;
            let y = monitor["y"].as_i64().unwrap_or(0) + (height - h) / 2;
            hypr_dispatch(
                &[
                    "resizewindowpixel",
                    &format!("exact {w} {h},address:{address}"),
                ],
                &format!("hl.dsp.window.resize({{ x = {w}, y = {h}, {window} }})"),
            )?;
            hypr_dispatch(
                &[
                    "movewindowpixel",
                    &format!("exact {x} {y},address:{address}"),
                ],
                &format!("hl.dsp.window.move({{ x = {x}, y = {y}, {window} }})"),
            )?;
        }
        hypr_dispatch(
            &["focuswindow", &format!("address:{address}")],
            &format!("hl.dsp.focus({{ {window} }})"),
        )?;
        anyhow::ensure!(
            hypr_active()?["address"].as_str() == Some(&address),
            "Hyprland did not focus the overlay"
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn copy_key_uses_existing_layout_keycode() {
        let symbols = [0, 0, 'c' as u32, 'C' as u32, 'v' as u32, 'V' as u32];
        assert_eq!(super::shortcut_keycode(8, 2, &symbols, 'c'), Some(9));
        assert_eq!(super::shortcut_keycode(8, 2, &symbols, 'v'), Some(10));
        assert_eq!(super::shortcut_keycode(8, 0, &[], 'c'), None);
    }
}
