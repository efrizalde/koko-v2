//! Domain state for Koko v2: a single-writer store with unidirectional
//! data flow.
//!
//! UI components emit [`Intent`]s; the store reduces them into [`State`];
//! side effects (daemon calls) are described as [`Effect`]s and executed
//! by the shell, which feeds results back as intents. The store itself is
//! synchronous and deterministic — every transition is unit-testable
//! without a socket or a clock.

pub mod composer;
pub mod coordinator;
pub mod dock;
pub mod find;
pub mod handoff;
pub mod icons;
pub mod menus;
pub mod onboarding;
pub mod projects; // M8 (W4)
pub mod requests;
pub mod sessions;
pub mod settings;
pub mod settings_model;
pub mod shell;
pub mod sidebar;
pub mod store;
pub mod transcript;
