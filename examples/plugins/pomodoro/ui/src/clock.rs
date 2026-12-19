//! `Clock.js`: seconds as `m:ss`.

pub(crate) fn format(seconds: i64) -> String {
    let whole = seconds.max(0);
    format!("{}:{:02}", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values Clock.js gives.
    #[test]
    fn formats_like_clock_js() {
        assert_eq!(format(0), "0:00");
        assert_eq!(format(9), "0:09");
        assert_eq!(format(61), "1:01");
        assert_eq!(format(25 * 60), "25:00");
        assert_eq!(format(-4), "0:00");
    }
}
