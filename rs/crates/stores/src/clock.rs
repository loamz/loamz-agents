use std::time::{SystemTime, UNIX_EPOCH};

#[must_use]
pub fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis()),
    )
    .unwrap_or(i64::MAX)
}

#[must_use]
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
