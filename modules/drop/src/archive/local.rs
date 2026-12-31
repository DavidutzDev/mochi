//! The local time ZIP keeps, in fields and with no zone, from and to a
//! moment, through libc.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `time` as a ZIP's date and time here. None outside 1980 to 2107, the
/// years it has room for.
pub fn to_zip(time: SystemTime) -> Option<zip::DateTime> {
    let seconds = time.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let time = libc::time_t::try_from(seconds).ok()?;
    // SAFETY: `tm` is plain data that `localtime_r` fills in completely; an
    // all-zero value is a valid starting point.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call, and `localtime_r` is the
    // thread-safe variant.
    if unsafe { libc::localtime_r(&time, &mut tm) }.is_null() {
        return None;
    }
    zip::DateTime::from_date_and_time(
        u16::try_from(tm.tm_year + 1900).ok()?,
        u8::try_from(tm.tm_mon + 1).ok()?,
        u8::try_from(tm.tm_mday).ok()?,
        u8::try_from(tm.tm_hour).ok()?,
        u8::try_from(tm.tm_min).ok()?,
        u8::try_from(tm.tm_sec).ok()?,
    )
    .ok()
}

/// The moment a ZIP's date and time name here.
pub fn from_zip(time: zip::DateTime) -> Option<SystemTime> {
    // SAFETY: as in `to_zip`, an all-zero `tm` is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = i32::from(time.year()) - 1900;
    tm.tm_mon = i32::from(time.month()) - 1;
    tm.tm_mday = i32::from(time.day());
    tm.tm_hour = i32::from(time.hour());
    tm.tm_min = i32::from(time.minute());
    tm.tm_sec = i32::from(time.second());
    // Whether daylight saving applies then is for mktime to work out.
    tm.tm_isdst = -1;
    // SAFETY: the pointer is valid for the call; mktime only normalizes the
    // fields it was given.
    let seconds = unsafe { libc::mktime(&mut tm) };
    let seconds = u64::try_from(seconds).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}
