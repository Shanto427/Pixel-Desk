//! Pixel Desk blur privacy mode (Windows).
//!
//! Instead of the stock blackout overlay, a helper process (this same exe,
//! `--pixel-blur-overlay`) puts a topmost, layered, acrylic-blur window over
//! every monitor. The client can still tell where/what work is happening
//! through the blur, but text, URLs and card numbers are unreadable. The
//! overlay is excluded from capture (`WDA_EXCLUDEFROMCAPTURE`), so the
//! controller keeps seeing the real desktop clearly. A Pixel Web logo and a
//! status pill stay visible on the primary monitor: this is a privacy
//! notice, not a stealth mode. Local input is blocked with the same hook the
//! stock privacy mode uses. While it is on, the protected session lock
//! ignores host-side disconnect requests until the controller releases it
//! or disconnects (app-level only; shutdown/Task Manager/network are not
//! blocked).

use super::{PrivacyMode, INVALID_PRIVACY_MODE_CONN_ID};
use crate::{platform::windows::get_user_token, privacy_mode::PrivacyModeState};
use base::platform::windows::is_windows_version_or_greater;
use hbb_common::{allow_err, bail, log, ResultType};
use std::{
    ffi::CString,
    io::Error,
    mem::size_of,
    time::{Duration, Instant},
};
use winapi::{
    shared::{
        minwindef::{BOOL, FALSE, LPARAM, TRUE},
        ntdef::{HANDLE, NULL},
        windef::{HDC, HMONITOR, HWND, RECT},
    },
    um::{
        handleapi::CloseHandle,
        libloaderapi::{GetModuleHandleA, GetProcAddress},
        processthreadsapi::{
            CreateProcessAsUserW, CreateProcessW, TerminateProcess, PROCESS_INFORMATION,
            STARTUPINFOW,
        },
        winbase::{WTSGetActiveConsoleSessionId, DETACHED_PROCESS},
        winuser::*,
    },
};

pub(super) const PRIVACY_MODE_IMPL: &str = super::PRIVACY_MODE_IMPL_WIN_BLUR;

/// Argument that turns this exe into the blur overlay helper process.
pub const BLUR_OVERLAY_ARG: &str = "--pixel-blur-overlay";

pub(super) const BLUR_WINDOW_CLASS: &str = "PixelDeskBlurWindowClass";
pub(super) const BLUR_WINDOW_NAME: &str = "PixelDeskBlurWindow";
const WM_PIXEL_BLUR_SHOW: u32 = WM_APP + 11;
const WM_PIXEL_BLUR_HIDE: u32 = WM_APP + 12;
const WM_PIXEL_BLUR_EXIT: u32 = WM_APP + 13;
const WM_PIXEL_VOICE_ON: u32 = WM_APP + 14;
const WM_PIXEL_VOICE_OFF: u32 = WM_APP + 15;
const BLUR_WINDOW_WAIT_MILLIS: u128 = 3_000;

/// Blur strength tuning (acceptance criteria): through the blur the client
/// must be able to see where/what work is being done — window and page
/// changes, movement, progress — but no text may be readable: card numbers,
/// URLs and personal info stay unreadable. DWM acrylic blur is stronger
/// than the approved mockup (gaussian radius 8 + light tint), so keep the
/// tints light; raise these alphas if a Windows test shows text leaking,
/// lower them if the client cannot follow the work.
const ACRYLIC_TINT_ABGR: u32 = 0xCC1C140A;
const BLUR_TINT_ALPHA: u8 = 205;
/// Tint used when acrylic is unavailable: privacy first, nearly opaque.
const FALLBACK_TINT_ALPHA: u8 = 238;
const BLUR_WINDOW_POLL_INTERVAL_MILLIS: u64 = 100;

pub(super) fn is_supported() -> bool {
    // SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) needs Windows 10 19041+.
    is_windows_version_or_greater(10, 0, 19041, 0, 0)
}

struct ProcessHandlers {
    hthread: u64,
    hprocess: u64,
}

impl Drop for ProcessHandlers {
    fn drop(&mut self) {
        self.reset();
    }
}

impl ProcessHandlers {
    fn reset(&mut self) {
        unsafe {
            if self.hprocess != 0 {
                let _res = TerminateProcess(self.hprocess as _, 0);
                CloseHandle(self.hprocess as _);
            }
            self.hprocess = 0;
            if self.hthread != 0 {
                CloseHandle(self.hthread as _);
            }
            self.hthread = 0;
        }
    }

    fn is_default(&self) -> bool {
        self.hthread == 0 && self.hprocess == 0
    }
}

pub struct PrivacyModeImpl {
    impl_key: String,
    conn_id: i32,
    handlers: ProcessHandlers,
}

impl PrivacyMode for PrivacyModeImpl {
    fn is_async_privacy_mode(&self) -> bool {
        false
    }

    fn init(&self) -> ResultType<()> {
        Ok(())
    }

    fn clear(&mut self) {
        allow_err!(self.turn_off_privacy(self.conn_id, None));
    }

    fn turn_on_privacy(&mut self, conn_id: i32) -> ResultType<bool> {
        if self.check_on_conn_id(conn_id)? {
            log::debug!("Blur privacy mode of conn {} is already on", conn_id);
            return Ok(true);
        }

        if self.handlers.is_default() {
            log::info!("turn_on_privacy (blur), helper not running, try start");
            self.start_helper()?;
        }

        // Block local input before the overlay becomes visible, so there is
        // no window where the client can click through to the real desktop.
        super::win_input::hook()?;
        if let Err(e) = self.show_blur_windows() {
            allow_err!(super::win_input::unhook());
            self.handlers.reset();
            return Err(e);
        }
        self.conn_id = conn_id;
        Ok(true)
    }

    fn turn_off_privacy(
        &mut self,
        conn_id: i32,
        state: Option<PrivacyModeState>,
    ) -> ResultType<()> {
        self.check_off_conn_id(conn_id)?;
        allow_err!(super::win_input::unhook());
        // Ask the helper to exit cleanly, then make sure it is gone. The
        // overlay must never outlive the session that turned it on.
        if let Ok(hwnds) = find_blur_hwnds() {
            for hwnd in &hwnds {
                unsafe {
                    PostMessageA(*hwnd, WM_PIXEL_BLUR_EXIT, 0, 0);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(150));
        self.handlers.reset();

        if self.conn_id != INVALID_PRIVACY_MODE_CONN_ID {
            if let Some(state) = state {
                allow_err!(super::set_privacy_mode_state(
                    conn_id,
                    state,
                    self.impl_key.clone(),
                    1_000
                ));
            }
            self.conn_id = INVALID_PRIVACY_MODE_CONN_ID;
        }
        Ok(())
    }

    #[inline]
    fn pre_conn_id(&self) -> i32 {
        self.conn_id
    }

    #[inline]
    fn get_impl_key(&self) -> &str {
        &self.impl_key
    }
}

impl PrivacyModeImpl {
    pub fn new(impl_key: &str) -> Self {
        Self {
            impl_key: impl_key.to_owned(),
            conn_id: INVALID_PRIVACY_MODE_CONN_ID,
            handlers: ProcessHandlers {
                hthread: 0,
                hprocess: 0,
            },
        }
    }

    fn start_helper(&mut self) -> ResultType<()> {
        let exe_file = std::env::current_exe()?;
        let exe = exe_file.to_string_lossy().to_string();
        let cmdline = format!("\"{}\" {}", exe, BLUR_OVERLAY_ARG);
        let app_utf16: Vec<u16> = exe.encode_utf16().chain(Some(0).into_iter()).collect();
        // The overlay must live on the interactive desktop. Without an
        // explicit desktop, a helper spawned from the SYSTEM service
        // lands on a non-interactive desktop: its windows exist but
        // never become visible to the client.
        let mut desktop_utf16: Vec<u16> = "WinSta0\\Default"
            .encode_utf16()
            .chain(Some(0).into_iter())
            .collect();
        let mut cmd_utf16: Vec<u16> = cmdline.encode_utf16().chain(Some(0).into_iter()).collect();

        unsafe {
            let mut start_info = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as _,
                lpReserved: NULL as _,
                lpDesktop: desktop_utf16.as_mut_ptr(),
                lpTitle: NULL as _,
                dwX: 0,
                dwY: 0,
                dwXSize: 0,
                dwYSize: 0,
                dwXCountChars: 0,
                dwYCountChars: 0,
                dwFillAttribute: 0,
                dwFlags: 0,
                wShowWindow: 0,
                cbReserved2: 0,
                lpReserved2: NULL as _,
                hStdInput: NULL as _,
                hStdOutput: NULL as _,
                hStdError: NULL as _,
            };
            let mut proc_info = PROCESS_INFORMATION {
                hProcess: NULL as _,
                hThread: NULL as _,
                dwProcessId: 0,
                dwThreadId: 0,
            };

            // The server may run as SYSTEM in session 0; the overlay has to
            // live in the interactive user's session, like the stock
            // topmost-window broker. Fall back to a plain spawn when there is
            // no separate user token (portable, already in the user session).
            let session_id = WTSGetActiveConsoleSessionId();
            let token = get_user_token(session_id, true);
            let created = if !token.is_null() {
                let res = CreateProcessAsUserW(
                    token,
                    app_utf16.as_ptr() as _,
                    cmd_utf16.as_mut_ptr() as _,
                    NULL as _,
                    NULL as _,
                    FALSE,
                    DETACHED_PROCESS,
                    NULL,
                    NULL as _,
                    &mut start_info,
                    &mut proc_info,
                );
                CloseHandle(token);
                res
            } else {
                0
            };
            let created = if created == 0 {
                CreateProcessW(
                    app_utf16.as_ptr() as _,
                    cmd_utf16.as_mut_ptr() as _,
                    NULL as _,
                    NULL as _,
                    FALSE,
                    DETACHED_PROCESS,
                    NULL,
                    NULL as _,
                    &mut start_info,
                    &mut proc_info,
                )
            } else {
                created
            };
            if created == 0 {
                bail!(
                    "Failed to create blur overlay helper {}, error {}",
                    exe,
                    Error::last_os_error()
                );
            }
            self.handlers.hthread = proc_info.hThread as _;
            self.handlers.hprocess = proc_info.hProcess as _;
        }

        // Wait until one overlay window per monitor exists.
        let monitor_count = get_monitor_rects()?.len().max(1);
        let tm_begin = Instant::now();
        loop {
            let hwnds = find_blur_hwnds()?;
            if hwnds.len() >= monitor_count {
                return Ok(());
            }
            if tm_begin.elapsed().as_millis() > BLUR_WINDOW_WAIT_MILLIS {
                self.handlers.reset();
                bail!(
                    "Blur overlay helper created {} of {} windows",
                    hwnds.len(),
                    monitor_count
                );
            }
            std::thread::sleep(Duration::from_millis(BLUR_WINDOW_POLL_INTERVAL_MILLIS));
        }
    }

    fn show_blur_windows(&mut self) -> ResultType<()> {
        let hwnds = find_blur_hwnds()?;
        if hwnds.is_empty() {
            bail!("No blur overlay window created");
        }
        for hwnd in &hwnds {
            unsafe {
                if FALSE == PostMessageA(*hwnd, WM_PIXEL_BLUR_SHOW, 0, 0) {
                    bail!(
                        "Failed to post blur show message, error {}",
                        Error::last_os_error()
                    );
                }
            }
        }
        let tm_begin = Instant::now();
        loop {
            let visible = find_blur_hwnds()?
                .iter()
                .filter(|hwnd| unsafe { FALSE != IsWindowVisible(**hwnd) })
                .count();
            if visible >= hwnds.len() {
                return Ok(());
            }
            // Cross-process PostMessage can be blocked (UIPI/session);
            // show the windows directly as a fallback.
            for hwnd in &hwnds {
                unsafe {
                    ShowWindow(*hwnd, SW_SHOWNOACTIVATE);
                    SetWindowPos(
                        *hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            if tm_begin.elapsed().as_millis() > BLUR_WINDOW_WAIT_MILLIS {
                // IsWindowVisible is unreliable across sessions (the
                // server may run as SYSTEM in session 0 while the
                // overlay lives in the user session): windows exist
                // and the helper shows them immediately on creation,
                // so do not fail privacy mode on this check.
                log::warn!("Blur overlay visibility check timed out; continuing");
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(BLUR_WINDOW_POLL_INTERVAL_MILLIS));
        }
    }
}

impl Drop for PrivacyModeImpl {
    fn drop(&mut self) {
        if self.conn_id != INVALID_PRIVACY_MODE_CONN_ID {
            allow_err!(self.turn_off_privacy(self.conn_id, None));
        }
    }
}

/// Show/hide the voice-call indicator on the blur overlay (best effort:
/// no overlay running means nothing to update).
pub fn set_voice_call_active(active: bool) {
    if let Ok(hwnds) = find_blur_hwnds() {
        let msg = if active {
            WM_PIXEL_VOICE_ON
        } else {
            WM_PIXEL_VOICE_OFF
        };
        for hwnd in hwnds {
            unsafe {
                PostMessageA(hwnd, msg, 0, 0);
            }
        }
    }
}

fn find_blur_hwnds() -> ResultType<Vec<HWND>> {
    let class_name = CString::new(BLUR_WINDOW_CLASS)?;
    let wndname = CString::new(BLUR_WINDOW_NAME)?;
    let mut hwnds = Vec::new();
    unsafe {
        let mut after = NULL as _;
        loop {
            let hwnd = FindWindowExA(
                NULL as _,
                after,
                class_name.as_ptr() as _,
                wndname.as_ptr() as _,
            );
            if hwnd.is_null() {
                break;
            }
            hwnds.push(hwnd);
            after = hwnd;
        }
    }
    Ok(hwnds)
}

fn get_monitor_rects() -> ResultType<Vec<RECT>> {
    let mut rects = Vec::new();
    unsafe {
        if FALSE
            == EnumDisplayMonitors(
                NULL as _,
                NULL as _,
                Some(enum_monitor_rect_proc),
                &mut rects as *mut Vec<RECT> as LPARAM,
            )
        {
            bail!(
                "Failed EnumDisplayMonitors, error {}",
                Error::last_os_error()
            );
        }
    }
    Ok(rects)
}

unsafe extern "system" fn enum_monitor_rect_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let rects = &mut *(lparam as *mut Vec<RECT>);
    let mut monitor_info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };
    if FALSE == GetMonitorInfoA(hmon, &mut monitor_info) {
        return FALSE;
    }
    rects.push(monitor_info.rcMonitor);
    TRUE
}

// ---------------------------------------------------------------------------
// Helper process: the overlay windows themselves.
// ---------------------------------------------------------------------------

pub fn run_blur_overlay_helper() {
    overlay::run();
}

mod overlay {
    use super::{
        BLUR_WINDOW_CLASS, BLUR_WINDOW_NAME, WM_PIXEL_BLUR_EXIT, WM_PIXEL_BLUR_HIDE,
        WM_PIXEL_BLUR_SHOW, WM_PIXEL_VOICE_OFF, WM_PIXEL_VOICE_ON,
    };
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    static VOICE_ACTIVE: AtomicBool = AtomicBool::new(false);
    /// hwnd -> (width, height, primary, acrylic), for re-rendering when
    /// the voice-call indicator changes.
    static WINDOW_INFO: Mutex<Option<HashMap<isize, (i32, i32, i32, i32, bool, bool)>>> = Mutex::new(None);
    use std::{ffi::CString, mem::size_of, ptr::null_mut};
    use winapi::{
        shared::{
            minwindef::{BOOL, FALSE, LPARAM, LRESULT, TRUE, UINT, WPARAM},
            ntdef::NULL,
            windef::{HDC, HMONITOR, HWND, POINT, RECT, SIZE},
        },
        um::{
            libloaderapi::{GetModuleHandleA, GetModuleHandleW, GetProcAddress},
            wingdi::*,
            winuser::*,
        },
    };

    const LOGO_PNG: &[u8] = include_bytes!("../../res/pixel-web-logo.png");
    const STATUS_TEXT_BN: &str = "এই মুহূর্তে আপনার ডিভাইসে কাজ চলছে…";
    const STATUS_TEXT_EN: &str =
        "Protected session locked by Pixel Web — controller will release after work. Please wait, do not turn off your PC";
    const VOICE_TEXT_EN: &str = "Voice call active — you can talk now";
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
    const MONITORINFOF_PRIMARY: u32 = 1;

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attribute: u32,
        data: *mut std::ffi::c_void,
        size_of_data: usize,
    }

    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
    type SetWindowDisplayAffinityFn = unsafe extern "system" fn(HWND, u32) -> BOOL;

    fn user32_proc<T>(name: &str) -> Option<T> {
        unsafe {
            let module = CString::new("user32.dll").ok()?;
            let hmodule = GetModuleHandleA(module.as_ptr() as _);
            if hmodule.is_null() {
                return None;
            }
            let proc_name = CString::new(name).ok()?;
            let proc = GetProcAddress(hmodule, proc_name.as_ptr() as _);
            if proc.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy(&proc))
            }
        }
    }

    /// Enable DWM acrylic blur behind the window. Returns false when the
    /// undocumented accent API is unavailable; the caller then falls back to
    /// a nearly opaque tint so privacy is kept either way.
    fn enable_acrylic_blur(hwnd: HWND) -> bool {
        // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4, WCA_ACCENT_POLICY = 19.
        // GradientColor is ABGR; a light tint keeps the work visible through
        // the blur while details stay unreadable.
        let mut policy = AccentPolicy {
            accent_state: 4,
            accent_flags: 0,
            gradient_color: super::ACRYLIC_TINT_ABGR,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attribute: 19,
            data: &mut policy as *mut _ as *mut std::ffi::c_void,
            size_of_data: size_of::<AccentPolicy>(),
        };
        match user32_proc::<SetWindowCompositionAttributeFn>("SetWindowCompositionAttribute") {
            Some(f) => unsafe { FALSE != f(hwnd, &mut data) },
            None => false,
        }
    }

    fn exclude_from_capture(hwnd: HWND) -> bool {
        match user32_proc::<SetWindowDisplayAffinityFn>("SetWindowDisplayAffinity") {
            Some(f) => unsafe { FALSE != f(hwnd, WDA_EXCLUDEFROMCAPTURE) },
            None => false,
        }
    }

    struct Monitor {
        rect: RECT,
        primary: bool,
    }

    fn monitors() -> Vec<Monitor> {
        let mut list = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                NULL as _,
                NULL as _,
                Some(enum_monitor_proc),
                &mut list as *mut Vec<Monitor> as LPARAM,
            );
        }
        if list.is_empty() {
            list.push(Monitor {
                rect: RECT {
                    left: 0,
                    top: 0,
                    right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
                    bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
                },
                primary: true,
            });
        }
        list
    }

    unsafe extern "system" fn enum_monitor_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam as *mut Vec<Monitor>);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
        };
        if FALSE == GetMonitorInfoA(hmon, &mut info) {
            return FALSE;
        }
        list.push(Monitor {
            rect: info.rcMonitor,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
        TRUE
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: UINT,
        w_param: WPARAM,
        l_param: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PIXEL_BLUR_SHOW => {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                0
            }
            WM_PIXEL_BLUR_HIDE => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_PIXEL_BLUR_EXIT => {
                DestroyWindow(hwnd);
                0
            }
            WM_PIXEL_VOICE_ON | WM_PIXEL_VOICE_OFF => {
                VOICE_ACTIVE.store(msg == WM_PIXEL_VOICE_ON, Ordering::SeqCst);
                let info = WINDOW_INFO
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|m| m.get(&(hwnd as isize)).copied());
                if let Some((_, _, width, height, primary, acrylic)) = info {
                    if primary {
                        render(hwnd, width, height, primary, acrylic);
                    }
                }
                0
            }
            WM_TIMER => {
                let info = WINDOW_INFO.lock().unwrap().as_ref().and_then(|m| m.get(&(hwnd as isize)).copied());
                if let Some((_, _, width, height, primary, acrylic)) = info {
                    render(hwnd, width, height, primary, acrylic);
                }
                // Stay topmost even if another window tries to come forward.
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    pub fn run() {
        unsafe {
            // Per-monitor DPI awareness so overlay geometry matches the
            // physical pixels the controller captures. Best effort.
            if let Some(f) = user32_proc::<unsafe extern "system" fn(i32) -> BOOL>(
                "SetProcessDpiAwarenessContext",
            ) {
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                let _ = f(-4);
            }

            let class_name: Vec<u16> = BLUR_WINDOW_CLASS
                .encode_utf16()
                .chain(Some(0).into_iter())
                .collect();
            let window_name: Vec<u16> = BLUR_WINDOW_NAME
                .encode_utf16()
                .chain(Some(0).into_iter())
                .collect();
            let hinstance = GetModuleHandleW(NULL as _);
            let wnd_class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: NULL as _,
                hCursor: LoadCursorW(NULL as _, IDC_ARROW),
                hbrBackground: NULL as _,
                lpszMenuName: NULL as _,
                lpszClassName: class_name.as_ptr(),
            };
            if RegisterClassW(&wnd_class) == 0 {
                return;
            }

            for monitor in monitors() {
                let width = monitor.rect.right - monitor.rect.left;
                let height = monitor.rect.bottom - monitor.rect.top;
                if width <= 0 || height <= 0 {
                    continue;
                }
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    class_name.as_ptr(),
                    window_name.as_ptr(),
                    WS_POPUP,
                    monitor.rect.left,
                    monitor.rect.top,
                    width,
                    height,
                    NULL as _,
                    NULL as _,
                    hinstance,
                    NULL as _,
                );
                if hwnd.is_null() {
                    continue;
                }
                let acrylic = false; // Acrylic accent overrides layered alpha -> transparent. Frosted tint only.
                // The controller must never see this overlay in the capture.
                let _ = exclude_from_capture(hwnd);
                WINDOW_INFO
                    .lock()
                    .unwrap()
                    .get_or_insert_with(HashMap::new)
                    .insert(hwnd as isize, (monitor.rect.left, monitor.rect.top, width, height, monitor.primary, acrylic));
                // Allow show/hide/exit messages from the parent process
                // even across integrity levels (UIPI).
                for msg in [WM_PIXEL_BLUR_SHOW, WM_PIXEL_BLUR_HIDE, WM_PIXEL_BLUR_EXIT, WM_PIXEL_VOICE_ON, WM_PIXEL_VOICE_OFF] {
                    ChangeWindowMessageFilterEx(hwnd, msg, 1, NULL as _);
                }
                // Show first, render after: a slow render must never
                // leave the window hidden.
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                render(hwnd, width, height, monitor.primary, acrylic);
                // Show immediately: relying on a cross-process show message
                // proved unreliable (windows never became visible). The
                // parent only starts the helper when turning privacy on and
                // kills it when turning off, so no hidden state is needed.
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                SetTimer(hwnd, 1, 120, None);
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, NULL as _, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Premultiplied BGRA pixel buffer, composited by hand so the layered
    /// window alpha is exact (GDI would zero the alpha channel).
    struct Canvas {
        width: i32,
        height: i32,
        pixels: Vec<u8>,
    }

    impl Canvas {
        fn new(width: i32, height: i32, tint: (u8, u8, u8, u8)) -> Self {
            let (r, g, b, a) = tint;
            let px = [
                (b as u32 * a as u32 / 255) as u8,
                (g as u32 * a as u32 / 255) as u8,
                (r as u32 * a as u32 / 255) as u8,
                a,
            ];
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            for chunk in pixels.chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
            Self {
                width,
                height,
                pixels,
            }
        }

        fn blend_pixel(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
            if x < 0 || y < 0 || x >= self.width || y >= self.height || a == 0 {
                return;
            }
            let idx = ((y * self.width + x) * 4) as usize;
            let inv = 255 - a as u32;
            let src = [b, g, r, a];
            for c in 0..4 {
                let s = if c == 3 {
                    a as u32
                } else {
                    src[c] as u32 * a as u32 / 255
                };
                self.pixels[idx + c] = (s + self.pixels[idx + c] as u32 * inv / 255).min(255) as u8;
            }
        }

        fn fill_rounded_rect(
            &mut self,
            x0: i32,
            y0: i32,
            x1: i32,
            y1: i32,
            radius: i32,
            rgba: (u8, u8, u8, u8),
        ) {
            for y in y0..y1 {
                for x in x0..x1 {
                    let cx = x.clamp(x0 + radius, x1 - radius - 1);
                    let cy = y.clamp(y0 + radius, y1 - radius - 1);
                    let dx = x - cx;
                    let dy = y - cy;
                    if dx * dx + dy * dy <= radius * radius {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3);
                    }
                }
            }
        }

        fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, rgba: (u8, u8, u8, u8)) {
            for y in (cy - radius)..=(cy + radius) {
                for x in (cx - radius)..=(cx + radius) {
                    let dx = x - cx;
                    let dy = y - cy;
                    if dx * dx + dy * dy <= radius * radius {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3);
                    }
                }
            }
        }

        fn draw_rgba(&mut self, img: &image::RgbaImage, x0: i32, y0: i32) {
            for (x, y, px) in img.enumerate_pixels() {
                self.blend_pixel(x0 + x as i32, y0 + y as i32, px[0], px[1], px[2], px[3]);
            }
        }
    }

    /// Render white text with GDI (proper Bengali shaping) into a mask and
    /// composite it by coverage. Returns the measured text width.
    fn draw_text(
        canvas: &mut Canvas,
        text: &str,
        font_face: &str,
        height_px: i32,
        bold: bool,
        center_x: i32,
        top: i32,
    ) -> i32 {
        unsafe {
            let screen_dc = GetDC(NULL as _);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = canvas.width;
            bmi.bmiHeader.biHeight = -canvas.height;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut winapi::ctypes::c_void = null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, NULL as _, 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(NULL as _, screen_dc);
                return 0;
            }
            let old_bitmap = SelectObject(mem_dc, bitmap as _);
            let face: Vec<u16> = font_face
                .encode_utf16()
                .chain(Some(0).into_iter())
                .collect();
            let font = CreateFontW(
                -height_px,
                0,
                0,
                0,
                if bold { FW_BOLD } else { FW_NORMAL },
                FALSE as u32,
                FALSE as u32,
                FALSE as u32,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                face.as_ptr(),
            );
            let old_font = SelectObject(mem_dc, font as _);
            SetTextColor(mem_dc, RGB(255, 255, 255));
            SetBkMode(mem_dc, TRANSPARENT as i32);
            let wide: Vec<u16> = text.encode_utf16().collect();
            let mut size: SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(mem_dc, wide.as_ptr(), wide.len() as i32, &mut size as *mut SIZE);
            let mut rect = RECT {
                left: center_x - canvas.width / 2,
                top,
                right: center_x + canvas.width / 2,
                bottom: top + height_px * 2,
            };
            DrawTextW(
                mem_dc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut rect,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            GdiFlush();
            let mask = std::slice::from_raw_parts(
                bits as *const u8,
                (canvas.width * canvas.height * 4) as usize,
            );
            for y in 0..canvas.height {
                for x in 0..canvas.width {
                    // BGRA mask: coverage is the (white) red channel.
                    let coverage = mask[((y * canvas.width + x) * 4 + 2) as usize];
                    if coverage > 0 {
                        canvas.blend_pixel(x, y, 255, 255, 255, coverage);
                    }
                }
            }
            SelectObject(mem_dc, old_font);
            SelectObject(mem_dc, old_bitmap);
            DeleteObject(font as _);
            DeleteObject(bitmap as _);
            DeleteDC(mem_dc);
            ReleaseDC(NULL as _, screen_dc);
            size.cx
        }
    }

    fn measure_text(text: &str, font_face: &str, height_px: i32, bold: bool) -> i32 {
        unsafe {
            let screen_dc = GetDC(NULL as _);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let face: Vec<u16> = font_face
                .encode_utf16()
                .chain(Some(0).into_iter())
                .collect();
            let font = CreateFontW(
                -height_px,
                0,
                0,
                0,
                if bold { FW_BOLD } else { FW_NORMAL },
                FALSE as u32,
                FALSE as u32,
                FALSE as u32,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                face.as_ptr(),
            );
            let old_font = SelectObject(mem_dc, font as _);
            let wide: Vec<u16> = text.encode_utf16().collect();
            let mut size: SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(mem_dc, wide.as_ptr(), wide.len() as i32, &mut size as *mut SIZE);
            SelectObject(mem_dc, old_font);
            DeleteObject(font as _);
            DeleteDC(mem_dc);
            ReleaseDC(NULL as _, screen_dc);
            size.cx
        }
    }

    fn capture_blurred(left: i32, top: i32, width: i32, height: i32) -> Option<image::RgbaImage> {
        unsafe {
            let screen_dc = GetDC(NULL as _);
            if screen_dc.is_null() { return None; }
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
            if mem_dc.is_null() || bitmap.is_null() { return None; }
            let old = SelectObject(mem_dc, bitmap as _);
            let ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, left, top, SRCCOPY);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width;
            bmi.bmiHeader.biHeight = -height;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut buf = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(mem_dc, bitmap, 0, height as u32, buf.as_mut_ptr() as _, &mut bmi, DIB_RGB_COLORS);
            SelectObject(mem_dc, old);
            DeleteObject(bitmap as _);
            DeleteDC(mem_dc);
            ReleaseDC(NULL as _, screen_dc);
            if ok == FALSE || lines == 0 { return None; }
            for px in buf.chunks_exact_mut(4) { px.swap(0, 2); px[3] = 255; }
            let img = image::RgbaImage::from_raw(width as u32, height as u32, buf)?;
            // Downscale 8x then upscale = strong blur, text unreadable.
            let small = image::imageops::resize(&img, (width / 8).max(1) as u32, (height / 8).max(1) as u32, image::imageops::FilterType::Triangle);
            let blurred = image::imageops::blur(&small, 6.0);
            Some(image::imageops::resize(&blurred, width as u32, height as u32, image::imageops::FilterType::Triangle))
        }
    }

    fn render(hwnd: HWND, width: i32, height: i32, primary: bool, acrylic: bool) {
        // With acrylic the DWM blur does the work and a light tint is enough;
        // without it, fall back to a nearly opaque tint (privacy first).
        let tint = if acrylic {
            (10, 16, 28, super::BLUR_TINT_ALPHA)
        } else {
            (10, 16, 28, super::FALLBACK_TINT_ALPHA)
        };
        let mut canvas = Canvas::new(width, height, (10, 16, 28, 255));
        // Real blur: capture screen (overlay excluded from capture), blur heavily.
        let origin = WINDOW_INFO.lock().unwrap().as_ref().and_then(|m| m.get(&(hwnd as isize)).copied()).map(|v| (v.0, v.1)).unwrap_or((0, 0));
        if let Some(bg) = capture_blurred(origin.0, origin.1, width, height) {
            canvas.draw_rgba(&bg, 0, 0);
            // Light navy wash over blurred image.
            for chunk in canvas.pixels.chunks_exact_mut(4) {
                chunk[0] = (chunk[0] as u32 * 200 / 255 + 28 * 55 / 255) as u8;
                chunk[1] = (chunk[1] as u32 * 200 / 255 + 16 * 55 / 255) as u8;
                chunk[2] = (chunk[2] as u32 * 200 / 255 + 10 * 55 / 255) as u8;
                chunk[3] = 255;
            }
        } else {
            canvas = Canvas::new(width, height, tint);
        }

        if primary {
            let scale = (height as f32 / 720.0).clamp(0.75, 2.0);
            let center_x = width / 2;
            let mut cursor_y = (height as f32 * 0.30) as i32;

            if let Ok(logo) = image::load_from_memory(LOGO_PNG) {
                let logo_w = ((width as f32 * 0.34) as u32).clamp(260, 460);
                let logo_h = logo.height() * logo_w / logo.width().max(1);
                let logo = image::imageops::resize(
                    &logo.to_rgba8(),
                    logo_w,
                    logo_h,
                    image::imageops::FilterType::Lanczos3,
                );
                canvas.draw_rgba(&logo, center_x - logo_w as i32 / 2, cursor_y);
                cursor_y += logo_h as i32 + (42.0 * scale) as i32;
            }

            // Status pill with live dot + Bengali line, English subline.
            let font_px = (34.0 * scale) as i32;
            let text_w = measure_text(STATUS_TEXT_BN, "Nirmala UI", font_px, true);
            let pill_h = (72.0 * scale) as i32;
            let pill_w = text_w + (96.0 * scale) as i32;
            let pill_x = center_x - pill_w / 2;
            canvas.fill_rounded_rect(
                pill_x,
                cursor_y,
                pill_x + pill_w,
                cursor_y + pill_h,
                pill_h / 2,
                (13, 20, 36, 215),
            );
            canvas.fill_circle(
                pill_x + (38.0 * scale) as i32,
                cursor_y + pill_h / 2,
                (8.0 * scale) as i32,
                (52, 211, 153, 255),
            );
            // Offset the text right of the dot.
            draw_text(
                &mut canvas,
                STATUS_TEXT_BN,
                "Nirmala UI",
                font_px,
                true,
                center_x + (26.0 * scale) as i32,
                cursor_y + (pill_h - font_px) / 2 - (4.0 * scale) as i32,
            );
            draw_text(
                &mut canvas,
                STATUS_TEXT_EN,
                "Segoe UI",
                (19.0 * scale) as i32,
                false,
                center_x,
                cursor_y + pill_h + (22.0 * scale) as i32,
            );
            if VOICE_ACTIVE.load(Ordering::SeqCst) {
                draw_text(
                    &mut canvas,
                    VOICE_TEXT_EN,
                    "Segoe UI",
                    (19.0 * scale) as i32,
                    true,
                    center_x,
                    cursor_y + pill_h + (52.0 * scale) as i32,
                );
            }
        }

        unsafe {
            let screen_dc = GetDC(NULL as _);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width;
            bmi.bmiHeader.biHeight = -height;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut winapi::ctypes::c_void = null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, NULL as _, 0);
            if !bitmap.is_null() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(
                    canvas.pixels.as_ptr(),
                    bits as *mut u8,
                    canvas.pixels.len(),
                );
                let old_bitmap = SelectObject(mem_dc, bitmap as _);
                let mut rect: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut rect);
                let dst = POINT {
                    x: rect.left,
                    y: rect.top,
                };
                let size = SIZE {
                    cx: width,
                    cy: height,
                };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA,
                };
                UpdateLayeredWindow(
                    hwnd, screen_dc, &dst as *const POINT as *mut POINT, &size as *const SIZE as *mut SIZE, mem_dc, &src as *const POINT as *mut POINT, 0, &blend as *const BLENDFUNCTION as *mut BLENDFUNCTION, ULW_ALPHA,
                );
                SelectObject(mem_dc, old_bitmap);
                DeleteObject(bitmap as _);
            }
            DeleteDC(mem_dc);
            ReleaseDC(NULL as _, screen_dc);
        }
    }
}
