use super::*;
use ink_engine::{TaskAction, TaskPreview};

impl Owner {
    pub fn begin_task(&self, author: &str, request_id: &str) -> Result<Arc<str>, Failure> {
        let mut engine = self.engine.lock();
        self.edit_root(engine.document(), author, request_id)?;
        engine.begin_task(author, request_id, uuid::Uuid::new_v4().to_string())
    }

    pub fn task_preview(&self, id: &str, author: &str) -> Result<TaskPreview, Failure> {
        self.engine.lock().task_preview(id, author)
    }

    pub fn apply_in_task(
        &self,
        page: &str,
        batch: Batch,
        task: Option<&str>,
    ) -> Result<(Change, Option<SceneChange>), Failure> {
        let Some(id) = task else {
            return self.apply_with_scenes(page, batch);
        };
        self.commit_with_scenes(|engine| {
            let root = self.edit_root(engine.document(), &batch.author, &batch.request_id)?;
            engine.apply_task(page, batch, id, root.as_deref())
        })
    }

    pub fn replay_task(
        &self,
        author: &str,
        request_id: &str,
        id: &str,
        base: u64,
        action: TaskAction,
        human: bool,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            let root = self.edit_root(engine.document(), author, request_id)?;
            engine.replay_task(author, request_id, id, base, action, human, root.as_deref())
        })
    }
}
