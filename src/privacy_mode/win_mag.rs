use super::win_topmost_window::PRIVACY_WINDOW_NAME;
use hbb_common::{bail, log, ResultType};
use std::time::Instant;

pub use super::win_topmost_window::PrivacyModeImpl;

pub(super) const PRIVACY_MODE_IMPL: &str = super::PRIVACY_MODE_IMPL_WIN_MAG;

pub fn create_capturer(
    privacy_mode_id: i32,
    origin: (i32, i32),
    width: usize,
    height: usize,
) -> ResultType<Option<scrap::CapturerMag>> {
    // Pixel Desk: every topmost-overlay privacy impl (Blur 1/2 and stock
    // Mode 1) keeps its overlay visible to ordinary capture, so a client
    // screenshot shows the blur/blackout instead of the clear desktop.
    // Only this capturer excludes the overlay (MagSetWindowFilterList),
    // which is what keeps the controller's view clear. Without this, the
    // DXGI/GDI capturer would send the blurred overlay to the controller.
    let impl_key = super::get_cur_impl_key().unwrap_or_default();
    if !matches!(
        impl_key.as_str(),
        PRIVACY_MODE_IMPL
            | super::PRIVACY_MODE_IMPL_WIN_BLUR
            | super::PRIVACY_MODE_IMPL_WIN_BLUR2
            | super::PRIVACY_MODE_IMPL_WIN_EXCLUDE_FROM_CAPTURE
    ) {
        return Ok(None);
    }

    match scrap::CapturerMag::new(origin, width, height) {
        Ok(mut c1) => {
            let mut ok = false;
            let check_begin = Instant::now();
            while check_begin.elapsed().as_secs() < 5 {
                match c1.exclude("", PRIVACY_WINDOW_NAME) {
                    Ok(false) => {
                        ok = false;
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    Err(e) => {
                        bail!(
                            "Failed to exclude privacy window {} - {}, err: {}",
                            "",
                            PRIVACY_WINDOW_NAME,
                            e
                        );
                    }
                    _ => {
                        ok = true;
                        break;
                    }
                }
            }
            if !ok {
                bail!(
                    "Failed to exclude privacy window {} - {} ",
                    "",
                    PRIVACY_WINDOW_NAME
                );
            }
            log::debug!("Create magnifier capture for {}", privacy_mode_id);
            Ok(Some(c1))
        }
        Err(e) => {
            bail!(format!("Failed to create magnifier capture {}", e));
        }
    }
}
