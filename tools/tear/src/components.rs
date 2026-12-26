use ink_engine::Engine;
use ink_model::{Command, Kind, Patch};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

const INSTANCES: [&str; 2] = ["primary", "secondary"];

#[derive(Serialize, Deserialize)]
pub enum Action {
    ChangeMaster,
    Override(usize),
    Reset(usize),
    Detach(usize),
    DeleteUsedMaster,
}

#[derive(Clone, Copy)]
enum Source {
    Inherited,
    Override(f32),
    Detached(f32),
}

pub struct Components {
    engine: Engine,
    master: f32,
    sources: [Source; 2],
}

impl Components {
    fn width(&self, index: usize) -> f32 {
        match self.sources[index] {
            Source::Inherited => self.master,
            Source::Override(width) | Source::Detached(width) => width,
        }
    }
}

impl Scenario for Components {
    const ID: &'static str = "ink-components";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let mut commands = vec![
            create("button", Kind::Frame, None),
            create("icon", Kind::Rectangle, Some("button")),
            update("icon", "height", 50.),
            update("icon", "fill", json!({"type":"solid","color":"#0047FF"})),
            Command::MakeComponent {
                id: "button".into(),
            },
        ];
        commands.extend(INSTANCES.map(|id| Command::Instantiate {
            master: "button".into(),
            id: id.into(),
            parent: None,
            x: 0.,
            y: 0.,
        }));
        commands.push(create("overlap", Kind::Rectangle, None));
        commands.push(update(
            "overlap",
            "fill",
            json!({"type":"solid","color":"#FF0000"}),
        ));
        Ok(Self {
            engine: start(commands)?,
            master: 100.,
            sources: [Source::Inherited; 2],
        })
    }

    fn choices(&self) -> Vec<Action> {
        let mut choices = vec![Action::ChangeMaster, Action::DeleteUsedMaster];
        for (i, source) in self.sources.iter().enumerate() {
            if matches!(source, Source::Detached(_)) {
                continue;
            }
            choices.push(Action::Override(i));
            if matches!(source, Source::Override(_)) {
                choices.push(Action::Reset(i));
            }
            if self
                .sources
                .iter()
                .all(|s| !matches!(s, Source::Detached(_)))
            {
                choices.push(Action::Detach(i));
            }
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let width = 110. + step as f32;
        let revision = self.engine.document().revision;
        let (command, label) = match action {
            Action::ChangeMaster => {
                self.master = width;
                (update("icon", "width", width), "master edit")
            }
            Action::Override(i) => {
                self.sources[i] = Source::Override(width);
                (
                    Command::Override {
                        id: INSTANCES[i].into(),
                        target: "icon".into(),
                        patch: Patch::from_iter([("width".into(), json!(width))]),
                    },
                    "override",
                )
            }
            Action::Reset(i) => {
                self.sources[i] = Source::Inherited;
                (
                    Command::Reset {
                        id: INSTANCES[i].into(),
                        target: Some("icon".into()),
                    },
                    "reset",
                )
            }
            Action::Detach(i) => {
                self.sources[i] = Source::Detached(self.width(i));
                (
                    Command::Detach {
                        id: INSTANCES[i].into(),
                    },
                    "detach",
                )
            }
            Action::DeleteUsedMaster => {
                let commands = vec![Command::Delete {
                    id: "button".into(),
                }];
                reject(
                    &mut self.engine,
                    batch("agent", step, revision, commands),
                    true,
                )?;
                return Ok("protected master");
            }
        };
        commit(
            &mut self.engine,
            batch("agent", step, revision, vec![command]),
        )?;
        Ok(label)
    }

    fn observe(&self) -> Value {
        let doc = self.engine.document();
        json!({"revision": doc.revision, "master": doc.nodes["icon"].width,
            "instances": INSTANCES.map(|id| (&doc.nodes[id].master, &doc.nodes[id].overrides))})
    }

    fn check(&self) -> Result<(), Failure> {
        let doc = self.engine.document();
        let drawn = doc.expanded().map_err(|e| Failure::assert("expand", e))?;
        expect_eq!("master-width", drawn.nodes["icon"].width, self.master);
        let scene = ink_scene::resolve(doc);
        let preview = ink_scene::thumbnail(&scene, "button", [256., 256.], 1.)
            .map_err(|e| Failure::assert("preview", e))?;
        expect_eq!(
            "preview-overflow",
            preview.width,
            self.master.min(256.) as u32
        );
        expect_eq!("preview-isolated", &preview.rgba[..4], &[0, 71, 255, 255]);
        let last = preview.rgba.len() - 1;
        expect_eq!("preview-transparent", preview.rgba[last], 0);
        for (i, id) in INSTANCES.iter().enumerate() {
            let detached = matches!(self.sources[i], Source::Detached(_));
            let master = (!detached).then_some("button");
            expect_eq!("component-link", doc.nodes[*id].master.as_deref(), master);
            let children = &drawn.nodes[*id].children;
            expect_eq!("icon-count", children.len(), 1);
            expect_eq!(
                "rendered-width",
                drawn.nodes[&children[0]].width,
                self.width(i)
            );
        }
        Ok(())
    }
}
