use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui_util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low or invalid. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if let Some(interval) = interval
        && interval >= VSYNC_INTERVAL_THRESHOLD
    {
        Ok(interval)
    } else if let Some(fallback) = retrieve_duration(
        timing_info.rateRefresh.uiDenominator as u64,
        timing_info.rateRefresh.uiNumerator as u64,
    ) && fallback >= VSYNC_INTERVAL_THRESHOLD
    {
        Ok(fallback)
    } else {
        Ok(DEFAULT_VSYNC_INTERVAL)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Option<Duration> {
    if counts == 0 || ticks_per_second == 0 {
        return None;
    }
    let nanos = (counts as u128)
        .checked_mul(1_000_000_000)?
        .checked_div(ticks_per_second as u128)?;
    let secs = u64::try_from(nanos / 1_000_000_000).ok()?;
    let subsec_nanos = (nanos % 1_000_000_000) as u32;
    Some(Duration::new(secs, subsec_nanos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrieve_duration_handles_rational_refresh_rates_and_qpc() {
        // 60/1 Hz -> ~16.666 ms (previously divided by zero!)
        let hz60 = retrieve_duration(1, 60).expect("60Hz interval");
        assert_eq!(hz60, Duration::from_nanos(16_666_666));

        // 59.94 Hz (60000 / 1001)
        let ntsc = retrieve_duration(1001, 60_000).expect("59.94Hz interval");
        assert_eq!(ntsc, Duration::from_nanos(16_683_333));

        // 144 Hz and 240 Hz
        assert_eq!(
            retrieve_duration(1, 144),
            Some(Duration::from_nanos(6_944_444))
        );
        assert_eq!(
            retrieve_duration(1, 240),
            Some(Duration::from_nanos(4_166_666))
        );

        // Standard 10 MHz QPC ticks for 60 Hz (~166,666 counts)
        let qpc = retrieve_duration(166_666, 10_000_000).expect("10MHz QPC interval");
        assert_eq!(
            qpc,
            Duration::from_micros(16_666) + Duration::from_nanos(600)
        );
    }

    #[test]
    fn retrieve_duration_rejects_zero_and_handles_large_values() {
        assert_eq!(retrieve_duration(0, 60), None);
        assert_eq!(retrieve_duration(1, 0), None);
        assert_eq!(retrieve_duration(0, 0), None);
        // u64::MAX / 1 fits cleanly in Duration::new(u64::MAX, 0) without panicking.
        assert_eq!(
            retrieve_duration(u64::MAX, 1),
            Some(Duration::new(u64::MAX, 0))
        );
    }
}
