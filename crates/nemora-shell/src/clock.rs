//! The computer's time zone, which the web view reads from JavaScript's `Date`.

/// Minutes east of UTC now, daylight saving included.
#[cfg(windows)]
pub fn utc_offset_min() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: the pointer is to a live structure of the type the call fills.
    let id = unsafe { GetTimeZoneInformation(&mut zone) };
    // `TIME_ZONE_ID_STANDARD` is 1, `TIME_ZONE_ID_DAYLIGHT` 2; UTC = local time + bias.
    let extra = match id {
        1 => zone.StandardBias,
        2 => zone.DaylightBias,
        _ => 0,
    };
    -i64::from(zone.Bias + extra)
}

#[cfg(not(windows))]
pub fn utc_offset_min() -> i64 {
    0
}

/// Today here, `YYYY-MM-DD`.
pub fn local_day() -> String {
    nemora_core::time::local_day(nemora_core::time::now_ms(), utc_offset_min())
}
