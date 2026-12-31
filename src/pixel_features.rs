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
//! Trusted whitelist security model (client-managed, no preset id):
//! - There is NO compiled-in trusted/preset controller id. Passwordless
//!   login is possible only for a controller id the client themselves
//!   added in Settings > Security > Whitelist on the host. Adding an id
//!   stores a `pending` entry in the `pixel-trusted-keys` config option;
//!   connecting alone never creates or overwrites an entry (no
//!   auto-trust on connect, including click-approve / switch-sides).
//! - Each controller keeps a per-host Ed25519 keypair (private key only
//!   on the controller, DPAPI-encrypted at rest on Windows; see
//!   `controller_trust_marker`). On the first *authorized* session after
//!   the client added the id as pending, the host enrolls the presented
//!   public key (`ed25519:<base64>`) — only into a pending entry, never
//!   overwriting an enrolled one. Removing the id in Settings revokes
//!   it; re-adding makes it pending again for a fresh enrollment.
//! - Login proof is a signature over
//!   `pixel-trust-v2|<host id>|<controller id>|<unix ts>|<nonce>`:
//!   the secret/private key never travels, timestamps must be within
//!   +/-120s and each nonce is single-use (replay cache), so a captured
//!   marker cannot be replayed. The controller only sends the marker
//!   on a secured stream and only for the default connection type
//!   (terminal / tunnel / camera / file transfer still need a password),
//!   so there is no plaintext fallback for trusted login. The id alone
//!   (self-reported) is never enough; host 2FA, if set, still applies.
//! - Legacy entries from the old preset-id/secret-hash model are not
//!   trusted: they must be removed and re-added by the client.

use hbb_common::{
    base64::{engine::general_purpose::STANDARD, Engine as _},
    config::{Config, LocalConfig},
    log,
    sodiumoxide::crypto::sign::{self, PublicKey, SecretKey, Signature},
};
use std::sync::Mutex;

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

/// Value stored for a client-added id that has not enrolled a key yet.
pub const TRUST_PENDING: &str = "pending";
const TRUST_ENROLLED_PREFIX: &str = "ed25519:";
const TRUST_TS_WINDOW_SECS: i64 = 120;

// Single-use nonces from accepted trusted logins (replay cache).
static USED_TRUST_NONCES: Mutex<Vec<(String, i64)>> = Mutex::new(Vec::new());

fn trust_message(host_id: &str, peer_id: &str, ts: i64, nonce: &str) -> Vec<u8> {
    format!(
        "pixel-trust-v2|{}|{}|{}|{}",
        bare_id(host_id),
        bare_id(peer_id),
        ts,
        nonce
    )
    .into_bytes()
}

/// Parse `v2.<ts>.<nonce>.<sig b64>.<public key b64>`.
fn parse_trust_marker(
    marker: &str,
) -> Option<(i64, String, [u8; 64], [u8; 32])> {
    let mut parts = marker.split('.');
    if parts.next()? != "v2" {
        return None;
    }
    let ts: i64 = parts.next()?.parse().ok()?;
    let nonce = parts.next()?.to_owned();
    if nonce.len() < 16 || nonce.len() > 64 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let sig = STANDARD.decode(parts.next()?).ok()?;
    let pk = STANDARD.decode(parts.next()?).ok()?;
    if parts.next().is_some() || sig.len() != 64 || pk.len() != 32 {
        return None;
    }
    let mut sig_arr = [0u8; 64];
    sig_arr.copy_from_slice(&sig);
    let mut pk_arr = [0u8; 32];
    pk_arr.copy_from_slice(&pk);
    Some((ts, nonce, sig_arr, pk_arr))
}

fn verify_trust_signature(
    host_id: &str,
    peer_id: &str,
    pk: [u8; 32],
    ts: i64,
    nonce: &str,
    sig: [u8; 64],
    now: i64,
) -> bool {
    if (now - ts).abs() > TRUST_TS_WINDOW_SECS {
        return false;
    }
    let _ = hbb_common::sodiumoxide::init();
    match Signature::from_bytes(&sig) {
        Ok(signature) => sign::verify_detached(
            &signature,
            &trust_message(host_id, peer_id, ts, nonce),
            &PublicKey(pk),
        ),
        Err(_) => false,
    }
}

fn record_trust_nonce(peer_id: &str, nonce: &str, now: i64) -> bool {
    let key = format!("{}|{}", bare_id(peer_id), nonce);
    let mut used = USED_TRUST_NONCES.lock().unwrap();
    used.retain(|(_, ts)| now - *ts <= TRUST_TS_WINDOW_SECS * 2);
    if used.iter().any(|(k, _)| *k == key) {
        return false;
    }
    used.push((key, now));
    true
}

fn trusted_map() -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&Config::get_option(OPT_TRUSTED_KEYS))
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Host side: may this peer log in without a password?
/// Only a client-added, enrolled id presenting a fresh, single-use
/// signature from the enrolled key. Never on id alone, never for a
/// pending or legacy entry.
pub fn trusted_login_ok(peer_id: &str, marker: Option<&str>) -> bool {
    let peer = bare_id(peer_id);
    if peer.is_empty() {
        return false;
    }
    let Some(stored) = trusted_map()
        .get(peer)
        .and_then(|v| v.as_str())
        .map(str::to_owned)
    else {
        return false;
    };
    let Some(pk_b64) = stored.strip_prefix(TRUST_ENROLLED_PREFIX) else {
        return false;
    };
    let Ok(pk) = STANDARD.decode(pk_b64) else {
        return false;
    };
    if pk.len() != 32 {
        return false;
    }
    let mut pk_arr = [0u8; 32];
    pk_arr.copy_from_slice(&pk);
    let Some((ts, nonce, sig, _presented_pk)) = marker.and_then(parse_trust_marker) else {
        return false;
    };
    let now = now_ts();
    // Verify against the enrolled key only; the presented key in the
    // marker is for pending enrollment and proves nothing here.
    if !verify_trust_signature(&Config::get_id(), peer, pk_arr, ts, &nonce, sig, now) {
        return false;
    }
    record_trust_nonce(peer, &nonce, now)
}

/// Host side: enroll the presented public key after an authorized
/// session, but ONLY into an entry the client added as `pending` in
/// Settings. Connecting never creates an entry and an enrolled key is
/// never overwritten; revoking/re-enrolling is remove + re-add in
/// Settings by the client.
pub fn store_trusted_secret(peer_id: &str, marker: &str) {
    let peer = bare_id(peer_id);
    if peer.is_empty() {
        return;
    }
    let Some((ts, nonce, sig, pk)) = parse_trust_marker(marker) else {
        return;
    };
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let mut map = trusted_map();
    if map.get(peer).and_then(|v| v.as_str()) != Some(TRUST_PENDING) {
        return;
    }
    // Proof of possession of the private key being enrolled.
    if !verify_trust_signature(&Config::get_id(), peer, pk, ts, &nonce, sig, now_ts()) {
        log::warn!("Pixel Desk: pending whitelist enrollment signature invalid");
        return;
    }
    map.insert(
        peer.to_owned(),
        serde_json::Value::String(format!("{TRUST_ENROLLED_PREFIX}{}", STANDARD.encode(pk))),
    );
    Config::set_option(
        OPT_TRUSTED_KEYS.to_owned(),
        serde_json::Value::Object(map).to_string(),
    );
    log::info!("Pixel Desk: whitelist key enrolled for client-added id");
}

// --- Controller-side private key storage ---
//
// On Windows the per-host Ed25519 secret key is encrypted with DPAPI
// (CryptProtectData, current-user scope, UI forbidden) before it is
// written to the local config, stored as `dpapi1:<base64>`. Another
// Windows user / offline disk copy cannot decrypt it; malware running
// as the same user still can, as with any user-scoped store. On other
// platforms there is no equivalent wired up here, so the key is stored
// as `plain1:<base64>` in the local config file (documented limit;
// Pixel Desk ships for Windows).
#[cfg(windows)]
fn dpapi_crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            optional_entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt_struct: *const std::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            optional_entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt_struct: *const std::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    let input = DataBlob {
        cb_data: data.len() as u32,
        pb_data: data.as_ptr() as *mut u8,
    };
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 || output.pb_data.is_null() {
        return None;
    }
    let result = unsafe {
        std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec()
    };
    unsafe {
        LocalFree(output.pb_data as *mut std::ffi::c_void);
    }
    Some(result)
}

fn protect_secret_key(sk: &[u8; 64]) -> String {
    #[cfg(windows)]
    if let Some(encrypted) = dpapi_crypt(sk, true) {
        return format!("dpapi1:{}", STANDARD.encode(encrypted));
    }
    format!("plain1:{}", STANDARD.encode(sk))
}

#[cfg(windows)]
fn dpapi_unprotect_b64(b64: &str) -> Option<Vec<u8>> {
    dpapi_crypt(&STANDARD.decode(b64).ok()?, false)
}

#[cfg(not(windows))]
fn dpapi_unprotect_b64(_b64: &str) -> Option<Vec<u8>> {
    None
}

fn unprotect_secret_key(stored: &str) -> Option<[u8; 64]> {
    let raw = if let Some(b64) = stored.strip_prefix("dpapi1:") {
        dpapi_unprotect_b64(b64)?
    } else if let Some(b64) = stored.strip_prefix("plain1:") {
        STANDARD.decode(b64).ok()?
    } else {
        // Legacy plaintext secret from the old model: not usable as a
        // signing key; caller regenerates and the host must re-enroll.
        return None;
    };
    if raw.len() != 64 {
        return None;
    }
    let mut sk = [0u8; 64];
    sk.copy_from_slice(&raw);
    Some(sk)
}

/// Controller side: signed trusted-login marker for `peer_id`, or None.
/// Generates and persists a per-host Ed25519 keypair on first use. The
/// caller must only send this on a secured stream (see client.rs);
/// enrollment additionally requires the client to have added this
/// controller's id as pending on the host.
pub fn controller_trust_marker(peer_id: &str) -> Option<String> {
    let peer = bare_id(peer_id);
    if peer.is_empty() {
        return None;
    }
    let _guard = JSON_OPTION_LOCK.lock().unwrap();
    let mut map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str::<serde_json::Value>(&LocalConfig::get_option(OPT_TRUST_SECRETS))
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
    let stored = map.get(peer).and_then(|v| v.as_str()).map(str::to_owned);
    let sk = stored.as_deref().and_then(unprotect_secret_key);
    let sk = match sk {
        Some(sk) => {
            // Migrate a plaintext-stored key to DPAPI on Windows.
            #[cfg(windows)]
            if stored.as_deref().map_or(false, |v| v.starts_with("plain1:")) {
                map.insert(
                    peer.to_owned(),
                    serde_json::Value::String(protect_secret_key(&sk)),
                );
                LocalConfig::set_option(
                    OPT_TRUST_SECRETS.to_owned(),
                    serde_json::Value::Object(map).to_string(),
                );
            }
            sk
        }
        None => {
            let _ = hbb_common::sodiumoxide::init();
            let (_pk, secret) = sign::gen_keypair();
            let sk = secret.0;
            map.insert(
                peer.to_owned(),
                serde_json::Value::String(protect_secret_key(&sk)),
            );
            LocalConfig::set_option(
                OPT_TRUST_SECRETS.to_owned(),
                serde_json::Value::Object(map).to_string(),
            );
            sk
        }
    };
    // libsodium secret key layout: seed || public key.
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&sk[32..]);
    let ts = now_ts();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let sig = sign::sign_detached(
        &trust_message(&peer, &Config::get_id(), ts, &nonce),
        &SecretKey(sk),
    );
    Some(format!(
        "v2.{ts}.{nonce}.{}.{}",
        STANDARD.encode(sig.to_bytes()),
        STANDARD.encode(pk)
    ))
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
    // HKLM only (see pixel_write_registry): never HKCU, which the client
    // user could write to spoof the privacy-screen logo.
    use winreg::{enums::*, RegKey};
    if let Ok((key, _)) =
        RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey("Software\\PixelDesk")
    {
        let _ = key.set_value("PrivacyLogo", &base64.to_owned());
    }
}

/// Host side (Windows): clear a previously stored custom logo, so a
/// controller with no custom logo (or one that removed it) gets the
/// embedded Pixel Web logo instead of a stale custom one.
#[cfg(windows)]
pub fn clear_privacy_logo() {
    use winreg::{enums::*, RegKey};
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("Software\\PixelDesk", KEY_WRITE)
    {
        let _ = key.delete_value("PrivacyLogo");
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
    fn id_alone_never_trusted() {
        assert!(!trusted_login_ok("123456789", None));
        assert!(!trusted_login_ok("123456789", Some("v2.0.00.invalid.invalid")));
        assert!(!trusted_login_ok("", None));
    }

    #[test]
    fn signature_verifies_once_and_replay_is_rejected() {
        let _ = hbb_common::sodiumoxide::init();
        let (pk, sk) = sign::gen_keypair();
        let now = now_ts();
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let sig = sign::sign_detached(
            &trust_message("111222333", "444555666", now, &nonce),
            &sk,
        );
        assert!(verify_trust_signature(
            "111222333", "444555666", pk.0, now, &nonce, sig.to_bytes(), now
        ));
        // Wrong host binding and stale timestamps fail.
        assert!(!verify_trust_signature(
            "999888777", "444555666", pk.0, now, &nonce, sig.to_bytes(), now
        ));
        assert!(!verify_trust_signature(
            "111222333",
            "444555666",
            pk.0,
            now,
            &nonce,
            sig.to_bytes(),
            now + TRUST_TS_WINDOW_SECS + 1
        ));
        assert!(record_trust_nonce("444555666", &nonce, now));
        assert!(!record_trust_nonce("444555666", &nonce, now));
    }
}
