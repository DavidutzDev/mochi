//! What QML read from `Quickshell.Hyprland`: Hyprland's windows, through its
//! IPC socket, and window addresses as the capture crate takes them. Not a
//! QML file. Off Hyprland, every call answers "none".

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

/// A window as the picker lists it, in the portal's shape (`windows.rs`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Window {
    /// What the portal wants back: `window:<handle>`.
    pub handle: String,
    pub class: String,
    pub title: String,
    /// Hyprland's address, `0x…`; empty when the portal had none.
    pub address: String,
}

/// An address with `0x` and leading zeros taken off, lower case, as
/// `Picker.qml`'s `bare` compares them.
pub(crate) fn bare(address: &str) -> String {
    let lower = address.trim().to_lowercase();
    let digits = lower.strip_prefix("0x").unwrap_or(&lower);
    digits.trim_start_matches('0').to_owned()
}

/// The address as the capture crate's `HyprlandWindow` takes it, when it is
/// one and Hyprland runs.
pub(crate) fn window_address(address: &str) -> Option<u64> {
    if !running() {
        return None;
    }
    parse_address(address)
}

fn parse_address(address: &str) -> Option<u64> {
    let digits = bare(address);
    if digits.is_empty() {
        return None;
    }
    u64::from_str_radix(&digits, 16).ok()
}

fn running() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

fn socket() -> Option<PathBuf> {
    let signature = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    [
        runtime.map(|dir| dir.join("hypr")),
        Some("/tmp/hypr".into()),
    ]
    .into_iter()
    .flatten()
    .map(|dir| dir.join(&signature).join(".socket.sock"))
    .find(|path| path.exists())
}

/// One request on Hyprland's socket, its JSON answer.
fn ask(request: &str) -> Option<Value> {
    let mut stream = UnixStream::connect(socket()?).ok()?;
    let limit = Some(Duration::from_secs(1));
    stream.set_read_timeout(limit).ok()?;
    stream.set_write_timeout(limit).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    serde_json::from_str(&answer).ok()
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Client {
    address: String,
    title: String,
    class: String,
    mapped: bool,
    monitor: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Monitor {
    id: i64,
    name: String,
}

/// Hyprland's mapped windows that aren't on a monitor Mochi made, as
/// `Picker.qml` lists them while switching a running share: each one's
/// address is its handle too. Blocking; run it off the main thread.
pub(crate) fn windows() -> Vec<Window> {
    let (Some(clients), Some(monitors)) = (ask("j/clients"), ask("j/monitors")) else {
        return Vec::new();
    };
    listed(&clients, &monitors)
}

fn listed(clients: &Value, monitors: &Value) -> Vec<Window> {
    let clients: Vec<Client> = mochi_ui_kit::payload(clients);
    let monitors: Vec<Monitor> = mochi_ui_kit::payload(monitors);
    let virtual_ids: Vec<i64> = monitors
        .iter()
        .filter(|monitor| mochi_ui_kit::outputs::is_virtual(&monitor.name))
        .map(|monitor| monitor.id)
        .collect();
    clients
        .into_iter()
        .filter(|client| client.mapped && !virtual_ids.contains(&client.monitor))
        .map(|client| Window {
            handle: client.address.clone(),
            address: client.address,
            title: client.title,
            class: client.class,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn addresses_compare_bare() {
        assert_eq!(bare("0x00005A3f"), "5a3f");
        assert_eq!(bare("5a3f"), "5a3f");
        assert_eq!(bare(""), "");
        assert_eq!(parse_address("0x64764aeb6e70"), Some(0x6476_4aeb_6e70));
        assert_eq!(parse_address(""), None);
        assert_eq!(parse_address("0x"), None);
        assert_eq!(parse_address("nope"), None);
    }

    #[test]
    fn switching_lists_mapped_windows_off_mochis_monitors() {
        let clients = json!([
            {"address": "0x1", "title": "Docs", "class": "firefox", "mapped": true, "monitor": 0},
            {"address": "0x2", "title": "Hidden", "class": "kitty", "mapped": false, "monitor": 0},
            {"address": "0x3", "title": "Copy", "class": "mochi", "mapped": true, "monitor": 1}
        ]);
        let monitors = json!([
            {"id": 0, "name": "DP-1"},
            {"id": 1, "name": "MOCHI-SHARE"}
        ]);
        assert_eq!(
            listed(&clients, &monitors),
            vec![Window {
                handle: "0x1".into(),
                class: "firefox".into(),
                title: "Docs".into(),
                address: "0x1".into(),
            }]
        );
    }
}
