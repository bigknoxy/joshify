//! Status line messages with a severity level and an optional expiry.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    pub text: String,
    pub level: StatusLevel,
    pub expires_at_ms: Option<u64>,
}

impl StatusMessage {
    /// Info message that expires 4 seconds after `now_ms`.
    pub fn info(text: impl Into<String>, now_ms: u64) -> Self {
        Self {
            text: text.into(),
            level: StatusLevel::Info,
            expires_at_ms: Some(now_ms.saturating_add(4000)),
        }
    }

    /// Warning message that expires 6 seconds after `now_ms`.
    pub fn warn(text: impl Into<String>, now_ms: u64) -> Self {
        Self {
            text: text.into(),
            level: StatusLevel::Warn,
            expires_at_ms: Some(now_ms.saturating_add(6000)),
        }
    }

    /// Error message that stays until it is replaced.
    pub fn error(text: impl Into<String>, _now_ms: u64) -> Self {
        Self {
            text: text.into(),
            level: StatusLevel::Error,
            expires_at_ms: None,
        }
    }

    /// True once `now_ms` has reached the expiry time, if there is one.
    pub fn is_expired(&self, now_ms: u64) -> bool {
        matches!(self.expires_at_ms, Some(t) if now_ms >= t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_expires_after_4s() {
        let msg = StatusMessage::info("test", 1000);
        assert!(!msg.is_expired(4999));
        assert!(msg.is_expired(5000));
    }

    #[test]
    fn warn_expires_after_6s() {
        let msg = StatusMessage::warn("test", 1000);
        assert!(!msg.is_expired(6999));
        assert!(msg.is_expired(7000));
    }

    #[test]
    fn error_never_expires() {
        let msg = StatusMessage::error("test", 1000);
        assert!(!msg.is_expired(u64::MAX));
    }
}
