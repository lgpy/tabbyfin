//! Quick Connect sign-in and device-authorization policy shared by desktop and Android shells.

use jellyfin::Error;
use jellyfin::models::QuickConnectResult;

use crate::CoreError;

/// What a shell should do after one Quick Connect state response.
///
/// Polling cadence, cancellation, and the follow-up authentication request remain shell-owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectPoll {
    /// Keep showing the code and poll again.
    Wait,
    /// Exchange the secret for a session.
    Authenticate,
    /// The server no longer knows the request; show the Quick Connect expiry message.
    Expired,
    /// Report the structured failure without treating it as an expired request.
    Failed(CoreError),
}

/// Classifies one state response without performing I/O.
///
/// Only [`Error::NotFound`] expires a Quick Connect request. Other failures retain their stable
/// [`CoreError`] code, message ID, and arguments so every shell renders the same failure.
pub fn poll(state: Result<QuickConnectResult, Error>) -> QuickConnectPoll {
    match state {
        Ok(state) if state.authenticated => QuickConnectPoll::Authenticate,
        Ok(_) => QuickConnectPoll::Wait,
        Err(Error::NotFound) => QuickConnectPoll::Expired,
        Err(error) => QuickConnectPoll::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// The first result of authorizing another device's Quick Connect code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectAuthorizationStep {
    /// The device is signed in.
    Done,
    /// A 401 can mean Quick Connect is off or a dead token; ask the server which.
    CheckEnabled,
    /// The request failed without needing the enabled check.
    Failed(CoreError),
}

/// The final result of authorizing another device's Quick Connect code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectAuthorization {
    /// The device is signed in.
    Done,
    /// A 401 was explained by Quick Connect being turned off.
    Off,
    /// The request failed, the token was rejected, or the enabled check itself failed.
    Failed(CoreError),
}

/// The result of the enabled check after an authorize response returned 401.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectEnabled {
    /// Quick Connect is turned off, explaining the 401.
    Off,
    /// Quick Connect is still on, so the token was rejected; or the check itself failed.
    Failed(CoreError),
}

/// Classifies the authorize response without performing I/O.
///
/// Only [`Error::Unauthorized`] needs [`enabled_after_unauthorized`]. Every other error retains
/// its structured identity, including NotFound for a wrong or expired code.
pub fn authorize(result: Result<(), Error>) -> QuickConnectAuthorizationStep {
    match result {
        Ok(()) => QuickConnectAuthorizationStep::Done,
        Err(Error::Unauthorized) => QuickConnectAuthorizationStep::CheckEnabled,
        Err(error) => QuickConnectAuthorizationStep::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// Resolves the enabled check requested by [`QuickConnectAuthorizationStep::CheckEnabled`].
///
/// `Ok(true)` preserves the original Unauthorized as a dead-token failure. An error from the
/// check remains that check's own failure rather than being misreported as a rejected token.
pub fn enabled_after_unauthorized(result: Result<bool, Error>) -> QuickConnectEnabled {
    match result {
        Ok(false) => QuickConnectEnabled::Off,
        Ok(true) => QuickConnectEnabled::Failed(CoreError::from_jellyfin(&Error::Unauthorized)),
        Err(error) => QuickConnectEnabled::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// Removes the whitespace used to group a code when it is read or typed.
pub fn normalize_code(typed: &str) -> String {
    typed.split_whitespace().collect()
}

#[cfg(test)]
mod tests {
    use jellyfin::Error;
    use jellyfin::models::QuickConnectResult;

    use super::{
        QuickConnectAuthorizationStep, QuickConnectEnabled, QuickConnectPoll, authorize, enabled_after_unauthorized,
        normalize_code, poll,
    };
    use crate::CoreError;

    fn state(authenticated: bool) -> QuickConnectResult {
        QuickConnectResult {
            authenticated,
            secret: "secret".into(),
            code: "482913".into(),
        }
    }

    #[test]
    fn pending_and_approved_responses_have_distinct_actions() {
        assert_eq!(poll(Ok(state(false))), QuickConnectPoll::Wait);
        assert_eq!(poll(Ok(state(true))), QuickConnectPoll::Authenticate);
    }

    #[test]
    fn only_a_missing_request_expires() {
        assert_eq!(poll(Err(Error::NotFound)), QuickConnectPoll::Expired);
        assert_eq!(
            poll(Err(Error::Unauthorized)),
            QuickConnectPoll::Failed(CoreError::from_jellyfin(&Error::Unauthorized)),
            "a dead token is not an expired Quick Connect code"
        );
    }

    #[test]
    fn other_failures_keep_their_structure_without_response_details() {
        let QuickConnectPoll::Failed(error) = poll(Err(Error::Status {
            status: 503,
            message: "secret response body".into(),
        })) else {
            panic!("a server failure must not wait or expire the request");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("503"));
        assert!(!format!("{error:?}").contains("secret response body"));
    }

    #[test]
    fn authorization_checks_enabled_only_for_unauthorized() {
        assert_eq!(authorize(Ok(())), QuickConnectAuthorizationStep::Done);
        assert_eq!(
            authorize(Err(Error::Unauthorized)),
            QuickConnectAuthorizationStep::CheckEnabled
        );
        assert_eq!(
            authorize(Err(Error::NotFound)),
            QuickConnectAuthorizationStep::Failed(CoreError::from_jellyfin(&Error::NotFound))
        );
    }

    #[test]
    fn enabled_check_distinguishes_off_dead_token_and_check_failure() {
        assert_eq!(enabled_after_unauthorized(Ok(false)), QuickConnectEnabled::Off);
        assert_eq!(
            enabled_after_unauthorized(Ok(true)),
            QuickConnectEnabled::Failed(CoreError::from_jellyfin(&Error::Unauthorized))
        );

        let QuickConnectEnabled::Failed(error) = enabled_after_unauthorized(Err(Error::Status {
            status: 500,
            message: "secret response body".into(),
        })) else {
            panic!("a failed enabled check must remain a failure");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{error:?}").contains("secret response body"));
    }

    #[test]
    fn typed_codes_drop_all_whitespace() {
        assert_eq!(normalize_code(" 123 456\t\n"), "123456");
        assert_eq!(normalize_code(" \t\n"), "");
    }
}
