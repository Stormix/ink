use std::{fs, time::Instant};

use ink_model::Document;
use ink_owner::{Library, Place, Reopen};

#[test]
fn private_chats_keep_a_blank_draft_reachable_and_leave_with_it() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let blank = Document::default();
    let draft = library.create(blank.clone()).unwrap();
    assert!(draft.load_chats().unwrap().is_none());
    draft
        .chat_store()
        .save(Some(b"draft conversation"))
        .unwrap();
    assert_eq!(*draft.snapshot().document, blank);
    assert!(library.recoveries().unwrap().is_empty());
    let Reopen::Stored(Place::Draft(id)) = draft.close_for_restart().unwrap() else {
        panic!("lost a draft with a saved conversation")
    };
    drop(draft);
    let reopened = library.open(&Place::Draft(id.clone())).unwrap();
    assert_eq!(
        reopened.load_chats().unwrap().unwrap(),
        b"draft conversation"
    );
    assert_eq!(*reopened.snapshot().document, blank);
    drop(reopened);
    library.delete_draft(&id).unwrap();
    assert!(
        fs::read_dir(root.path().join("chats"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn history_follows_first_save_and_rename_but_never_a_copy_or_fork() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.chat_store().save(Some(b"private messages")).unwrap();
    let first = root.path().join("First.ink");
    owner.save_as(&first).unwrap();
    assert_eq!(owner.load_chats().unwrap().unwrap(), b"private messages");
    assert!(
        !fs::read_to_string(&first)
            .unwrap()
            .contains("private messages")
    );
    let pending = owner.chat_store();
    let moved = owner.rename("Second", "human", "rename").unwrap().unwrap();
    assert_eq!(owner.load_chats().unwrap().unwrap(), b"private messages");
    pending.save(Some(b"updated")).unwrap();
    fs::copy(&moved, &first).unwrap();
    let copy = library.open(&Place::File(first.clone())).unwrap();
    assert!(copy.load_chats().unwrap().is_none());
    copy.chat_store().save(Some(b"copy only")).unwrap();
    drop(copy);

    let pending = owner.chat_store();
    let fork = root.path().join("Fork.ink");
    owner.save_as(&fork).unwrap();
    pending.save(Some(b"racing a fork")).unwrap();
    assert!(owner.load_chats().unwrap().is_none());
    drop(owner);
    let library = Library::at(root.path()).unwrap();
    let original = library.open(&Place::File(moved)).unwrap();
    let copy = library.open(&Place::File(first)).unwrap();
    assert_eq!(original.load_chats().unwrap().unwrap(), b"updated");
    assert_eq!(copy.load_chats().unwrap().unwrap(), b"copy only");
    assert!(
        library
            .open(&Place::File(fork))
            .unwrap()
            .load_chats()
            .unwrap()
            .is_none()
    );
}

#[test]
fn replacing_a_design_at_the_same_path_does_not_expose_its_chats() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let path = root.path().join("Work.ink");
    let original = library.create(Document::default()).unwrap();
    original.save_as(&path).unwrap();
    original.chat_store().save(Some(b"original only")).unwrap();
    drop(original);
    let saved = fs::read(&path).unwrap();
    let place = Place::file(&path).unwrap();
    fs::write(&path, serde_json::to_vec(&Document::default()).unwrap()).unwrap();
    let replacement = library.open(&place).unwrap();
    assert!(replacement.load_chats().unwrap().is_none());
    replacement.chat_store().save(Some(b"replacement")).unwrap();
    drop(replacement);
    fs::write(&path, saved).unwrap();
    let reopened = library.open(&place).unwrap();
    assert_eq!(reopened.load_chats().unwrap().unwrap(), b"original only");
}

#[test]
fn delayed_saves_and_agent_requests_cannot_restore_deleted_chats() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    let older = owner.chat_store();
    let latest = owner.chat_store();
    let permit = owner
        .issue_permit("agent", None, None, Instant::now)
        .unwrap();
    for agent in [owner.for_request(None), owner.for_request(Some(permit))] {
        assert!(agent.load_chats().is_err());
        assert!(agent.chat_store().save(None).is_err());
    }
    latest.save(Some(b"latest")).unwrap();
    older.save(Some(b"older")).unwrap();
    assert_eq!(owner.load_chats().unwrap().unwrap(), b"latest");
    let delayed = owner.chat_store();
    owner.chat_store().save(None).unwrap();
    delayed.save(Some(b"late")).unwrap();
    let place = owner.status().place.unwrap();
    drop(owner);
    assert!(
        library
            .open(&place)
            .unwrap()
            .load_chats()
            .unwrap()
            .is_none()
    );
}
