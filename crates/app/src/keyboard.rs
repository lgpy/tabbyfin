//! What a text field holds, for the soft keyboard.
//!
//! A field records its [`Kind`] in the app state while it has the keyboard, and Android's
//! soft keyboard suits itself to it (URL layout for an address, no suggestions for a name, a
//! Search action key for a search field). On the desktop the kind is only recorded. Rune's
//! text fields take an `InputMode` too; the field widget maps `Kind` to it and reports the
//! focused field's kind back through the state for Android `android.rs` to read.

/// What a field holds, which Android's soft keyboard suits itself to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Anything: the keyboard as it comes.
    #[default]
    Text,
    /// A server address or another URL: the keyboard's URL layout, without suggestions.
    Url,
    /// A name, such as a user name: no suggestions, and no personalised learning.
    Name,
    /// A search, whose action key says Search rather than Done.
    Search,
    /// A password: masked entry (the field's own secure mode says the same to Rune).
    Password,
}

impl Kind {
    /// Rune's input mode for this kind, for the field widget to hand `text_input`.
    pub fn input_mode(self) -> rune::InputMode {
        match self {
            Kind::Text => rune::InputMode::default(),
            Kind::Url => rune::InputMode::Url,
            Kind::Name => rune::InputMode::Text,
            Kind::Search => rune::InputMode::Search,
            // Secure masking is the TextEdit's own (`secure()`), not an input mode.
            Kind::Password => rune::InputMode::Text,
        }
    }
}
