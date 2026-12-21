//! Structured errors shared by core services and their shell bridges.

use std::collections::BTreeMap;
use std::fmt;

/// A stable machine code, a localization message ID, and that message's arguments.
///
/// Core never returns a prelocalized string. Shells choose the locale and render `message_id`
/// with `args`; bridges can preserve all three fields without parsing an error string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError {
    pub code: String,
    pub message_id: String,
    pub args: BTreeMap<String, String>,
}

impl CoreError {
    pub fn new(code: impl Into<String>, message_id: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message_id: message_id.into(),
            args: BTreeMap::new(),
        }
    }

    pub fn with_arg(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.args.insert(key.into(), value.into());
        self
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.code, self.message_id)?;
        if !self.args.is_empty() {
            write!(f, " {:?}", self.args)?;
        }
        Ok(())
    }
}

impl std::error::Error for CoreError {}

#[cfg(test)]
mod tests {
    use super::CoreError;

    #[test]
    fn coded_errors_keep_their_message_and_arguments_structured() {
        let error = CoreError::new("server", "shell-error-status").with_arg("status", "500");
        assert_eq!(error.code, "server");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
    }
}
