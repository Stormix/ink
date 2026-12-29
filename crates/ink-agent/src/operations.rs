//! The desktop and agent surfaces share decisions about review and handoff.

use crate::Level;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolId {
    Capture,
    Lint,
    Compare,
    BeginTask,
    TaskPreview,
    Undo,
    Redo,
}

impl ToolId {
    pub(crate) const fn method(self) -> &'static str {
        match self {
            Self::Compare => "compare",
            _ => self.name(),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Lint => "lint",
            Self::Compare => "compare_screenshot",
            Self::BeginTask => "begin_task",
            Self::TaskPreview => "task_preview",
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    pub const fn minimum(self) -> Level {
        match self {
            Self::Capture | Self::Lint | Self::Compare | Self::TaskPreview => Level::Review,
            Self::BeginTask | Self::Undo | Self::Redo => Level::Edit,
        }
    }

    /// Screenshot comparison can load a local file, outside an inspection-only chat's grant.
    pub const fn available_in_review_chat(self) -> bool {
        match self {
            Self::Capture | Self::Lint | Self::TaskPreview => true,
            Self::Compare | Self::BeginTask | Self::Undo | Self::Redo => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Local,
    Human,
    Shared(ToolId),
}

macro_rules! operations {
    ($($operation:ident $id:literal => $route:expr),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Operation { $($operation),+ }

        impl Operation {
            pub const ALL: &[Self] = &[$(Self::$operation),+];

            pub const fn id(self) -> &'static str {
                match self { $(Self::$operation => $id),+ }
            }

            pub const fn route(self) -> Route {
                match self { $(Self::$operation => $route),+ }
            }
        }
    };
}

use Route::{Human, Local, Shared};

operations! {
    NumberedCapture "numbered-capture" => Shared(ToolId::Capture),
    Pick "pick" => Shared(ToolId::Capture),
    Measure "measure" => Shared(ToolId::Capture),
    Review "review" => Local,
    Lint "lint" => Shared(ToolId::Lint),
    LocateFinding "locate-finding" => Local,
    PreviewFix "preview-fix" => Local,
    ApplyFix "apply-fix" => Human,
    AcceptProposal "accept-proposal" => Human,
    OpenReady "ready-to-build" => Local,
    PreviousReady "previous-ready-frame" => Local,
    NextReady "next-ready-frame" => Local,
    MarkReady "mark-ready" => Human,
    UnmarkReady "unmark-ready" => Human,
    CopySummary "copy-summary" => Human,
    ExportHandoff "export-handoff" => Human,
    CompareScreenshot "compare-with-screenshot" => Shared(ToolId::Compare),
    AttachProof "compare-with-build" => Human,
    GrantAccess "grant-access" => Human,
    RevokeAccess "revoke-access" => Human,
    AssignVariation "assign-variation" => Human,
    OpenStarter "open-starter" => Local,
    PasteHtml "paste-html" => Local,
    ImportHtml "import-html" => Human,
    FontStudio "font-studio" => Local,
    ApplyFonts "apply-fonts" => Human,
    CompareSizes "compare-sizes" => Shared(ToolId::Capture),
    BeginTask "begin-task" => Shared(ToolId::BeginTask),
    PreviewTask "preview-task" => Shared(ToolId::TaskPreview),
    UndoTask "undo-task" => Shared(ToolId::Undo),
    RedoTask "redo-task" => Shared(ToolId::Redo),
    SelectionColors "selection-colors" => Local,
    ReplaceColors "replace-colors" => Human,
    AttachFont "attach-font" => Human,
    UpgradeGrid "grid/upgrade" => Human,
    SaveCheckpoint "save-checkpoint" => Human,
    RestoreCheckpoint "restore-checkpoint" => Human,
    DeleteCheckpoint "delete-checkpoint" => Human,
    CompareVision "compare/vision" => Local,
    TidySelection "tidy-up" => Human,
    DownloadCutoutModel "cutout-download" => Human,
    RemoveCutoutModel "cutout-remove" => Human,
    PreviewCutout "cutout-start" => Local,
    ApplyCutout "cutout-apply" => Human,
    ToggleCutout "cutout-toggle" => Human,
    DiscardCutout "cutout-discard" => Human,
    InspectSaved "inspect-saved" => Human,
    Textconv "textconv" => Human,
    PreviewBacking "preview-backing" => Local,
    ApplyBacking "lint-backing-add" => Human,
}
