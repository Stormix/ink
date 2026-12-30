use ink_agent::Proposal;
use rune::{Image, ImageCache};

pub(super) struct Change {
    pub proposal: Proposal,
    pub original: Image,
    pub proposed: Image,
    /// A picture for each frame of `proposal.shader`.
    pub frames: Vec<Image>,
    pub decision: Decision,
    pub selection: Option<(usize, usize)>,
}
pub(super) enum Decision {
    Pending,
    Applied(u64),
    Declined,
    Failed(String),
}
impl Change {
    pub fn new(proposal: Proposal, images: &ImageCache) -> Self {
        Self {
            original: images.load(proposal.original.clone()),
            proposed: images.load(proposal.proposed.clone()),
            frames: proposal
                .shader
                .iter()
                .flat_map(|proof| &proof.frames)
                .map(|frame| images.load(frame.png.clone()))
                .collect(),
            proposal,
            decision: Decision::Pending,
            selection: None,
        }
    }
}
