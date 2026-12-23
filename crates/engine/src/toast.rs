//! A notification's words and its one action. Showing it, and for how long, is the shell's.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Error,
}

/// What a toast's button does. The shell carries it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    OpenUrl(String),
    /// Puts a resume position back, for the undo of *Remove from Continue Watching*.
    RestoreResume {
        item_id: String,
        name: String,
        position: jellyfin::Ticks,
    },
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: Kind,
    pub title: Option<String>,
    pub text: String,
    pub action: Option<(String, ToastAction)>,
}

impl Toast {
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(Kind::Info, text.into())
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self::new(Kind::Success, text.into())
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self::new(Kind::Error, text.into())
    }

    fn new(kind: Kind, text: String) -> Self {
        Self {
            kind,
            title: None,
            text,
            action: None,
        }
    }

    /// A bold line above the text.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// A compact button at the toast's right end. Clicking it closes the toast.
    pub fn action(mut self, label: impl Into<String>, action: ToastAction) -> Self {
        self.action = Some((label.into(), action));
        self
    }

    /// The button's action, for tests to read.
    pub fn attached_action(&self) -> Option<&ToastAction> {
        self.action.as_ref().map(|(_, action)| action)
    }
}
