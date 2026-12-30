//! Pixel Desk next-version features (Rust core side).
//!
//! Declared from `common.rs` (`#[path = "pixel_features.rs"]`) so no other
//! module file needs to change. Everything here is additive: stock paths
//! keep working when the Pixel options below are empty.
//!
//! Login markers: the controller appends `\u{1}PIXEL<KEY>:<value>` segments
//! to `LoginRequest.my_name` (same pattern as the existing `PIXELTEXT`).
//! The host strips every marker in `handle_login_request_without_validation`
//! before the name reaches the connection manager / audit log, but only
//! *acts* on them after the connection is authorized (see
//! `Connection::apply_pixel_pending`). Acting pre-auth would let any
//! unauthenticated peer set the privacy text/logo or plant a trust secret.
//!
//! Trusted whitelist security model:
//! - Passwordless login is accepted only when the peer id is the compiled-in
//!   Pixel Web preset id AND the presented `PIXELTRUST` secret matches the
//!   hash stored host-side in the `pixel-trusted-keys` config option
//!   (JSON map id -> sha256 hex of the secret; the secret itself is never
//!   stored on the host). The id alone is self-reported and never enough.
//! - Secrets are per-host: generated/stored controller-side in the local
//!   option `pixel-trust-secrets` (JSON map peer id -> secret), so a host
//!   that learns its secret cannot impersonate the preset id to other
//!   hosts. Each is first established on its host after a
//!   password-authenticated (or client click-approved) session from the
//!   preset id. It is a bearer secret: anyone who copies it from the
//!   controller's local config can impersonate the preset id to that
//!   host until the host entry is removed. Removing trust = delete the id
//!   entry from `pixel-trusted-keys`, via Settings > Security > Whitelist
//!   on the host (or `--option pixel-trusted-keys '{}'` on an installed,
//!   elevated host, or by editing the config file).

use hbb_common::{
    config::{Config, LocalConfig},
    log,
    sha2::{Digest, Sha256},
};
use std::sync::Mutex;

/// Pixel Web main controller id, compiled in. Only this id can ever be
/// trusted for passwordless login, and only with a matching secret.
pub const PIXEL_PRESET_ID: &str = "433641247";

pub const OPT_TRUSTED_KEYS: &str = "pixel-trusted-keys";
pub const OPT_TRUST_SECRETS: &str = "pixel-trust-secrets";
pub const OPT_SESSION_LOG: &str = "pixel-session-log";
pub const OPT_ADDRESS_BOOK: &str = "pixel-address-book";
pub const OPT_PRIVACY_LOGO: &str = "pixel-privacy-logo";
pub const OPT_AUTO_RECONNECT_RESTART: &str = "pixel-auto-reconnect-after-restart";

/// Upper bound for the logo carried in the login name. Larger logos are
/// skipped (the bundled logo is shown instead) rather than bloating every
/// login request.
pub const MAX_LOGO_CHARS: usize = 200_000;

const SESSION_LOG_CAP: usize = 200;

// Serializes read-modify-write of the JSON local options within this
// process. Other Pixel Desk processes (main window vs session window) can
// still race; entries are best-effort bookkeeping, not security state.
static JSON_OPTION_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub struct PixelMarkers {
    pub text: Option<String>,
    pub trust_secret: Option<String>,
    pub logo: Option<String>,
}

/// Split `my_name` into the display name and any Pixel markers.
/// Unknown `\u{1}` segments are dropped from the display name too, so a
/// peer cannot smuggle control characters into the CM window.
pub fn parse_markers(my_name: &str) -> (String, PixelMarkers) {
    let mut parts = my_name.split('\u{1}');
    let name = parts.next().unwrap_or_default().to_owned();
    let mut markers = PixelMarkers::default();
    for part in parts {
        if let Some(v) = part.strip_prefix("PIXELTEXT:") {
            markers.text = Some(v.to_owned());
        } else if let Some(v) = part.strip_prefix("PIXELTRUST:") {
            markers.trust_secret = Some(v.to_owned());
        } else if let Some(v) = part.strip_prefix("PIXELLOGO:") {
            if v.len() <= MAX_LOGO_CHARS {
                markers.logo = Some(v.to_owned());
            } else {
                log::warn!("Pixel Desk: ignoring oversized privacy logo in login");
            }
        }
    }
    (name, markers)
}

fn bare_id(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}

pub fn is_preset_id(id: &str) -> bool {
    bare_id(id) == PIXEL_PRESET_ID
}

fn secret_hash(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn trusted_map() -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&Config::get_option(OPT_TRUSTED_KEYS))
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Host side: may this peer log in without a password?
/// Never on id alone: preset id AND a stored, matching secret hash.
pub fn trusted_login_ok(peer_id: &str, secret: Option<&str>) -> bool {
    if !is_preset_id(peer_id) {
        return false;
    }
    let Some(secret) = secret.filter(|s| s.len() >= 32) else {
        return false;
    };
    match trusted_map().get(PIXEL_PRESET_ID).and_then(|v| v.as_str()) {
        Some(stored) => ct_eq(stored, &secret_hash(secret)),
        None => false,
    }
}

/// Host side: remember (hash of) the secret after an authenticated session
/// from the preset id. No-op for any other id.
pub fn store_trusted_secret(peer_id: &str, secret: &str) {
    if !is_preset_id(peer_id) || secret.len() < 32 {
        return;
    }
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let mut map = trusted_map();
    map.insert(
        PIXEL_PRESET_ID.to_owned(),
        serde_json::Value::String(secret_hash(secret)),
    );
    Config::set_option(
        OPT_TRUSTED_KEYS.to_owned(),
        serde_json::Value::Object(map).to_string(),
    );
    log::info!("Pixel Desk: trusted key stored for preset id");
}

/// Controller side: the per-host secret to present to `peer_id`,
/// generating and persisting one on first use. Only the preset-id
/// machine generates secrets; other controllers present nothing and log
/// in with a password as usual.
pub fn controller_trust_secret(peer_id: &str) -> Option<String> {
    if !is_preset_id(&Config::get_id()) || peer_id.is_empty() {
        return None;
    }
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let mut map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str::<serde_json::Value>(&LocalConfig::get_option(OPT_TRUST_SECRETS))
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
    if let Some(existing) = map.get(peer_id).and_then(|v| v.as_str()) {
        if existing.len() >= 32 {
            return Some(existing.to_owned());
        }
    }
    let secret = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    map.insert(
        peer_id.to_owned(),
        serde_json::Value::String(secret.clone()),
    );
    LocalConfig::set_option(
        OPT_TRUST_SECRETS.to_owned(),
        serde_json::Value::Object(map).to_string(),
    );
    Some(secret)
}

/// Controller side: logo value for the login marker, if set and small
/// enough. The value is whatever the UI stored in `pixel-privacy-logo`
/// (data URI or bare base64); the host normalizes it.
pub fn controller_privacy_logo() -> Option<String> {
    let logo = LocalConfig::get_option(OPT_PRIVACY_LOGO);
    let logo = logo.trim();
    if logo.is_empty() {
        return None;
    }
    if logo.len() > MAX_LOGO_CHARS {
        log::warn!(
            "Pixel Desk: privacy logo is {} chars, over the {} limit; not sending",
            logo.len(),
            MAX_LOGO_CHARS
        );
        return None;
    }
    Some(logo.to_owned())
}

/// Host side (Windows): write the received logo to the registry value the
/// privacy overlay/DLL reads (`Software\PixelDesk\PrivacyLogo`, base64,
/// data-URI prefix stripped), mirroring `pixel_write_registry`'s
/// `PrivacyText`. Call only after authorization.
#[cfg(windows)]
pub fn store_privacy_logo(logo: &str) {
    let base64 = logo
        .split_once(";base64,")
        .map(|(_, rest)| rest)
        .unwrap_or(logo)
        .trim();
    if base64.is_empty() || base64.len() > MAX_LOGO_CHARS {
        return;
    }
    use winreg::{enums::*, RegKey};
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Ok((key, _)) = RegKey::predef(hive).create_subkey("Software\\PixelDesk") {
            let _ = key.set_value("PrivacyLogo", &base64.to_owned());
        }
    }
}

/// Host side (Windows): clear a previously stored custom logo, so a
/// controller with no custom logo (or one that removed it) gets the
/// embedded Pixel Web logo instead of a stale custom one.
#[cfg(windows)]
pub fn clear_privacy_logo() {
    use winreg::{enums::*, RegKey};
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(
            "Software\\PixelDesk",
            KEY_WRITE,
        ) {
            let _ = key.delete_value("PrivacyLogo");
        }
    }
}

#[cfg(not(windows))]
pub fn store_privacy_logo(_logo: &str) {}

#[cfg(not(windows))]
pub fn clear_privacy_logo() {}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Controller side: record a session start in `pixel-session-log`
/// (JSON array, capped) and refresh `pixel-address-book`
/// (JSON object peer -> {name, last}). Any still-open entry for the same
/// peer is closed first, so a missed end hook does not leave `dur: null`
/// entries piling up.
pub fn record_session_start(peer: &str, name: &str, blur: bool) {
    if peer.is_empty() {
        return;
    }
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let ts = now_ts();
    let mut log_entries: Vec<serde_json::Value> =
        serde_json::from_str(&LocalConfig::get_option(OPT_SESSION_LOG)).unwrap_or_default();
    for entry in log_entries.iter_mut().rev() {
        if entry.is_object()
            && entry.get("peer").and_then(|v| v.as_str()) == Some(peer)
            && entry.get("dur").map(|v| v.is_null()).unwrap_or(false)
        {
            if let Some(start) = entry.get("ts").and_then(|v| v.as_i64()) {
                entry["dur"] = serde_json::json!((ts - start).max(0));
            }
            break;
        }
    }
    log_entries.push(serde_json::json!({
        "ts": ts,
        "peer": peer,
        "name": name,
        "dur": serde_json::Value::Null,
        "blur": blur,
    }));
    if log_entries.len() > SESSION_LOG_CAP {
        let excess = log_entries.len() - SESSION_LOG_CAP;
        log_entries.drain(..excess);
    }
    LocalConfig::set_option(
        OPT_SESSION_LOG.to_owned(),
        serde_json::Value::Array(log_entries).to_string(),
    );

    let mut book: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str::<serde_json::Value>(&LocalConfig::get_option(OPT_ADDRESS_BOOK))
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
    let entry = book
        .entry(peer.to_owned())
        .or_insert_with(|| serde_json::json!({}));
    if !entry.is_object() {
        *entry = serde_json::json!({});
    }
    if !name.is_empty() {
        entry["name"] = serde_json::json!(name);
    }
    entry["last"] = serde_json::json!(ts);
    LocalConfig::set_option(
        OPT_ADDRESS_BOOK.to_owned(),
        serde_json::Value::Object(book).to_string(),
    );
}

/// Controller side: close the open log entry for `peer`, best effort.
/// `blur` is the privacy-mode state at end of session, when known.
pub fn record_session_end(peer: &str, blur: Option<bool>) {
    if peer.is_empty() {
        return;
    }
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let mut log_entries: Vec<serde_json::Value> =
        serde_json::from_str(&LocalConfig::get_option(OPT_SESSION_LOG)).unwrap_or_default();
    let ts = now_ts();
    let mut changed = false;
    for entry in log_entries.iter_mut().rev() {
        if entry.is_object()
            && entry.get("peer").and_then(|v| v.as_str()) == Some(peer)
            && entry.get("dur").map(|v| v.is_null()).unwrap_or(false)
        {
            if let Some(start) = entry.get("ts").and_then(|v| v.as_i64()) {
                entry["dur"] = serde_json::json!((ts - start).max(0));
                if let Some(blur) = blur {
                    entry["blur"] = serde_json::json!(blur);
                }
                changed = true;
            }
            break;
        }
    }
    if changed {
        LocalConfig::set_option(
            OPT_SESSION_LOG.to_owned(),
            serde_json::Value::Array(log_entries).to_string(),
        );
    }
}

/// Whether auto-reconnect after a remote restart is allowed.
/// Default on (existing behaviour); only an explicit "N" turns it off.
pub fn auto_reconnect_after_restart() -> bool {
    LocalConfig::get_option(OPT_AUTO_RECONNECT_RESTART) != "N"
}

/// Host side, Windows: clear the clipboard and the Win+V clipboard
/// history when an authorized session ends, so nothing copied during
/// the session (card numbers, passwords) stays on the client's machine.
///
/// Notes / limits:
/// - `ClearHistory` is all-or-nothing: Windows exposes no supported
///   per-item delete by time from here, so the client's own earlier
///   Win+V items are cleared too. That is the requested behaviour.
/// - Browser autofill is deliberately NOT touched: there is no safe way
///   to delete only this session's autofill entries without risking the
///   client's saved logins/cards, and deleting saved client data is out
///   of scope. Session-only browser data is the browser's own
///   private/incognito window, which the controller should use.
/// - Runs on a helper thread; the clipboard belongs to the interactive
///   session this server process runs in.
#[cfg(windows)]
pub fn cleanup_clipboard_after_session() {
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        use winapi::um::winuser::{CloseClipboard, EmptyClipboard, OpenClipboard};
        // Another app may hold the clipboard briefly; retry a few times.
        for _ in 0..10 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                unsafe {
                    EmptyClipboard();
                    CloseClipboard();
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Win+V history via the WinRT clipboard API; no WinRT feature is
        // compiled into this crate, so use PowerShell's built-in WinRT
        // projection. CREATE_NO_WINDOW = 0x0800_0000.
        let script = "try{[Windows.ApplicationModel.DataTransfer.Clipboard,\
            Windows.ApplicationModel.DataTransfer,ContentType=WindowsRuntime]::ClearHistory()}catch{}";
        match std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(0x0800_0000)
            .spawn()
        {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(e) => log::warn!("Pixel Desk: clipboard history clear failed to start: {e}"),
        }
    });
}

#[cfg(not(windows))]
pub fn cleanup_clipboard_after_session() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_stripped_from_name() {
        let (name, m) =
            parse_markers("Pixel Web\u{1}PIXELTEXT:Work in progress\u{1}PIXELTRUST:abc");
        assert_eq!(name, "Pixel Web");
        assert_eq!(m.text.as_deref(), Some("Work in progress"));
        assert_eq!(m.trust_secret.as_deref(), Some("abc"));
        assert!(m.logo.is_none());
    }

    #[test]
    fn preset_id_matches_bare_and_cross_server() {
        assert!(is_preset_id(PIXEL_PRESET_ID));
        assert!(is_preset_id("433641247@rs-ny.rustdesk.com"));
        assert!(!is_preset_id("433641248"));
        assert!(!is_preset_id(""));
    }

    #[test]
    fn id_alone_never_trusted() {
        assert!(!trusted_login_ok(PIXEL_PRESET_ID, None));
        assert!(!trusted_login_ok(PIXEL_PRESET_ID, Some("short")));
        assert!(!trusted_login_ok("123456789", Some(&"a".repeat(64))));
    }
}
