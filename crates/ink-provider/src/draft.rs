//! A canvas program while the provider is still writing its tool call.

use serde_json::{Map, Value};

use super::Session;
use super::partial::arguments;

/// The newest state of one tool call. Each one replaces the last for that call.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub call: String,
    /// What has arrived of the arguments: every finished one, and the program up to its last whole
    /// character. `None` once the call has run or was given up.
    pub arguments: Option<Map<String, Value>>,
}

/// The argument that grows while it is useful to look at.
const PROGRAM: &str = "source";

impl Session {
    /// `text` is the JSON of the arguments so far.
    pub(super) fn draft(&mut self, call: &str, text: &str) {
        let Some(arguments) = arguments(text, PROGRAM) else {
            return;
        };
        if !arguments.contains_key(PROGRAM) {
            return;
        }
        self.drafting.insert(call.to_owned());
        self.publish_draft(Draft {
            call: call.to_owned(),
            arguments: Some(arguments),
        });
    }

    pub(super) fn draft_done(&mut self, call: &str) {
        if self.drafting.remove(call) {
            self.publish_draft(Draft {
                call: call.to_owned(),
                arguments: None,
            });
        }
    }

    fn publish_draft(&self, draft: Draft) {
        let mut output = self.output.lock().unwrap();
        let wake = output.is_empty();
        match output.drafts.iter_mut().find(|d| d.call == draft.call) {
            Some(known) => *known = draft,
            None => output.drafts.push(draft),
        }
        drop(output);
        if wake {
            (self.wake)();
        }
    }
}
