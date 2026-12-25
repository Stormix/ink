use std::marker::PhantomData;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tear_host::{Choice, ErasedTest, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World};

pub trait Scenario: Sized + 'static {
    const ID: &'static str;
    type Action: Serialize + DeserializeOwned + Send;
    fn open() -> Result<Self, Failure>;
    fn choices(&self) -> Vec<Self::Action>;
    fn apply(&mut self, action: Self::Action, step: usize) -> Result<&'static str, Failure>;
    fn observe(&self) -> Value;
    fn check(&self) -> Result<(), Failure>;
}

struct Runner<S>(PhantomData<fn() -> S>);

pub fn model<S: Scenario>() -> Box<dyn ErasedTest> {
    Box::new(Runner::<S>(PhantomData))
}

impl<S: Scenario> Host for Runner<S> {
    type App = S;
    type Action = (usize, S::Action);
    type Reply = &'static str;
    type Snap = Value;

    fn open(&self, _: &HostCtx) -> Result<S, Failure> {
        S::open()
    }

    fn act(
        &self,
        app: &mut S,
        (step, action): Self::Action,
        _: &HostCtx,
    ) -> Result<Self::Reply, Failure> {
        app.apply(action, step)
    }

    fn observe(&self, app: &S, _: &HostCtx) -> Option<Value> {
        Some(app.observe())
    }
}

impl<S: Scenario> Test for Runner<S> {
    type State = String;
    type Action = S::Action;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: S::ID.into(),
            hosts: vec!["ink".into()],
            max_steps: Some(32),
            description: None,
            bug: None,
            services: None,
            concurrency: None,
            allow_pending: None,
            processes: None,
            cover: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("ink", Runner::<S>(PhantomData))
    }

    fn state(&self) -> String {
        String::new()
    }

    fn choices(&self, w: &World<'_, String>) -> Vec<Choice<S::Action>> {
        w.app::<S>("ink")
            .choices()
            .into_iter()
            .map(Choice::exact)
            .collect()
    }

    fn act(&self, w: &mut World<'_, String>, action: S::Action) -> Result<(), Failure> {
        w.send("ink", (w.step, action));
        Ok(())
    }

    fn reply(&self, w: &mut World<'_, String>, _: &Sent, reply: Value) -> Result<(), Failure> {
        *w.state =
            serde_json::from_value(reply).map_err(|e| Failure::assert("outcome", e.to_string()))?;
        Ok(())
    }

    fn check(&self, w: &World<'_, String>) -> Result<(), Failure> {
        if !w.state.is_empty() {
            w.collect(w.state.as_str());
        }
        w.app::<S>("ink").check()
    }
}
