//! Agent Team 内核：Agent Registry + Stage Controller + Artifact Handoff +
//! Quality Gate + Bounded Fix Loop。
//!
//! 新架构在 `novelforge-engine` 内与旧 `workflow.rs` 并存，逐步迁移。

pub mod agents;
pub mod artifacts;
pub mod context;
pub mod director;
pub mod orchestrator;
pub mod persistence;
pub mod prompts;
pub mod registry;
pub mod router;
pub mod runner;

pub mod pipelines;
