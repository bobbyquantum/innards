use std::sync::{Arc, Mutex, PoisonError};

use super::Clipboard;

/// A page may write to the clipboard, but is only shown it when the user
/// pastes: then the text is here before the keys arrive.
pub struct SystemClipboard {
    text: Arc<Mutex<String>>,
}

impl SystemClipboard {
    pub(crate) fn of(text: Arc<Mutex<String>>) -> Self {
        Self { text }
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> String {
        self.text.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    fn set(&mut self, text: &str) {
        *self.text.lock().unwrap_or_else(PoisonError::into_inner) = text.into();
        innards_host::web::copy(text);
    }
}
