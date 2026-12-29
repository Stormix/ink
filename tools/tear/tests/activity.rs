use ink_model::{Document, Presence};
use ink_owner::{Owner, SESSION_SLOTS, fallback_slot};
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn colors_follow_connections(seed: u16) {
    let owner = Owner::new(Document::default()).unwrap();
    let connect = |session: &str| {
        owner.present(Presence {
            session: session.into(),
            name: "Agent".into(),
            ..Presence::default()
        });
        owner.session_slot(session).unwrap()
    };
    for i in 0..SESSION_SLOTS {
        prop_assert_eq!(connect(&i.to_string()), i);
    }
    let extra = format!("extra-{seed}");
    let shared = connect(&extra);
    prop_assert_eq!(shared, fallback_slot(&extra));
    let free = (shared + 1) % SESSION_SLOTS;
    owner.disconnect(&free.to_string());
    prop_assert_eq!(connect(&extra), shared);
    prop_assert_eq!(connect("next"), free);
    owner.present(Presence {
        session: "human".into(),
        human: true,
        ..Presence::default()
    });
    prop_assert_eq!(owner.session_slot("human"), None);
}
