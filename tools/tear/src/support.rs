use ink_engine::Engine;
use ink_model::{Batch, Change, Command, Document, Kind, Node, Patch};
use serde_json::Value;
use tear_host::{Failure, expect_eq};

pub fn blank() -> Document {
    Document {
        id: "board".into(),
        ..Document::default()
    }
}

pub fn create(id: &str, kind: Kind, parent: Option<&str>) -> Command {
    Command::Create {
        node: Node {
            id: id.into(),
            name: id.into(),
            kind,
            ..Node::default()
        },
        parent: parent.map(str::to_owned),
        index: None,
    }
}

pub fn update(id: &str, field: &str, value: impl Into<Value>) -> Command {
    Command::Update {
        id: id.into(),
        patch: Patch::from_iter([(field.into(), value.into())]),
    }
}

pub fn batch(author: &str, step: usize, base_revision: u64, commands: Vec<Command>) -> Batch {
    Batch {
        author: author.into(),
        request_id: format!("edit-{step}"),
        base_revision,
        label: format!("Edit {step}"),
        commands,
    }
}

pub fn start(commands: Vec<Command>) -> Result<Engine, Failure> {
    let mut engine = Engine::new(blank()).map_err(|e| Failure::assert("open", e))?;
    commit(&mut engine, batch("setup", 0, 0, commands))?;
    Ok(engine)
}

pub fn commit(engine: &mut Engine, batch: Batch) -> Result<Change, Failure> {
    let before = engine.document().revision;
    let id = batch.request_id.clone();
    let author = batch.author.clone();
    let change = engine
        .apply(batch)
        .map_err(|e| Failure::assert("expected-commit", e.to_string()))?;
    expect_eq!("commit-id", change.request_id, id);
    expect_eq!("commit-author", change.author, author);
    expect_eq!("commit-revision", change.revision, before + 1);
    expect_eq!("live-revision", engine.document().revision, before + 1);
    expect_eq!(
        "published-change",
        engine.changes_since(before),
        Some([&change])
    );
    Ok(change)
}

pub fn reject(engine: &mut Engine, batch: Batch, conflict: bool) -> Result<(), Failure> {
    let before = engine.shared_document();
    let history = engine.history().count();
    let Err(err) = engine.apply(batch) else {
        return Err(Failure::assert(
            "unexpected-commit",
            "invalid batch committed",
        ));
    };
    expect_eq!("rejection-kind", !err.conflicts.is_empty(), conflict);
    expect_eq!("rejection-revision", err.revision, before.revision);
    expect_eq!("atomic-rejection", engine.document(), *before);
    expect_eq!("rejected-history", engine.history().count(), history);
    expect_eq!(
        "rejected-events",
        engine.changes_since(before.revision),
        Some(Vec::<Change>::new())
    );
    Ok(())
}
