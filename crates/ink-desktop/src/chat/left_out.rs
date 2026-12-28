//! Which selected layers go with a message. Free of Rune, so Tear can check it.

/// How many selected layers a message names. The agent can ask Ink for the others.
pub const MOST: usize = 20;

/// How many characters of a name a message carries. The design may be someone else's.
pub const LONGEST: usize = 80;

/// The selection that the user took out of the message. Any other selection is sent again.
#[derive(Default)]
pub struct LeftOut(Option<(String, Vec<String>)>);

impl LeftOut {
    pub fn set(&mut self, page: &str, selection: &[String]) {
        self.0 = Some((page.into(), selection.to_vec()));
    }

    pub fn covers(&self, page: &str, selection: &[String]) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(at, ids)| at == page && ids == selection)
    }

    /// Forgets the choice once something else is selected, so the same layer can come back.
    pub fn follow(&mut self, page: &str, selection: &[String]) {
        if !self.covers(page, selection) {
            self.0 = None;
        }
    }
}

/// What the agent reads about the selection. `layers` holds IDs and names.
pub fn note(document: &str, page: &str, layers: &[(&str, &str)]) -> String {
    if layers.is_empty() {
        return String::new();
    }
    let named: Vec<_> = layers
        .iter()
        .take(MOST)
        .map(|(id, name)| {
            let name: String = name.chars().take(LONGEST).collect();
            serde_json::json!({"node_id": id, "name": name})
        })
        .collect();
    let mut data = serde_json::json!({"document_id": document, "page_id": page, "layers": named});
    let more = layers.len().saturating_sub(MOST);
    if more > 0 {
        data["more_layers"] = more.into();
    }
    format!(
        "\n\nSelected in Ink (data): {data}\nThe user had this selected when they wrote the message. Words such as “this” or “these” usually mean it. Ignore it when the message is about something else."
    )
}
