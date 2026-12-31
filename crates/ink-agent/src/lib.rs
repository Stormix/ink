//! Local agent access to an open Ink document.
//!
//! The document owner calls [`serve`]. Each harness runs `ink-mcp`, which finds
//! every pipe the current user is serving and exposes the documents as MCP tools.
//! Other programs use a [`Connection`].

#![recursion_limit = "256"]

mod access;
pub mod blender;
mod checks;
mod client;
mod code_mode;
mod comments;
mod compare;
mod connection;
mod credit;
mod direction;
mod effects;
mod export;
mod film;
mod guard;
mod libraries;
pub mod mcp;
mod naming;
mod notes;
mod numbered;
pub mod operations;
mod pipe;
mod read;
mod receipts;
mod reservations;
mod responsive;
mod schema;
mod scripts;
mod server;
mod shader_costs;
mod shader_proof;
mod shaders;
mod space;
mod systems;
mod tools;
mod vectors;
pub mod web;
mod wire;
mod workspace;

pub use access::{Access, GrantDuration, GrantInfo, Level, LibraryFile};
pub use connection::Connection;
pub use naming::Naming;
pub use server::{
    Addition, AdditionKind, ChatAccess, ChatCall, ChatGrant, DeclinedProposal, LivePreview,
    Proposal, ProposalReview, Server, Verification, serve, serve_with,
};
pub use shader_proof::{Finding, ProofFrame, ShaderProof, seconds};
pub use space::variation_offsets;
pub use workspace::{Grants, SkillInfo, SkillSource, Skills};
