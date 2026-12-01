//! The local calendar day, for the daily score reset.

/// Days since 1970-01-01 in local time. Unix uses the system time zone;
/// elsewhere the day follows UTC.
pub fn today() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64);
    (now + utc_offset(now)).div_euclid(86_400)
}

#[cfg(unix)]
fn utc_offset(now: i64) -> i64 {
    let time = now as libc::time_t;
    // SAFETY: localtime_r writes only into the zeroed `tm` we pass it.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            0
        } else {
            tm.tm_gmtoff as i64
        }
    }
}

#[cfg(not(unix))]
fn utc_offset(_now: i64) -> i64 {
    0
}
