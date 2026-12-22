//! Quick Connect sign-in polling policy shared by desktop and Android shells.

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

#[cfg(test)]
mod tests {
    use jellyfin::Error;
    use jellyfin::models::QuickConnectResult;

    use super::{QuickConnectPoll, poll};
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
}
