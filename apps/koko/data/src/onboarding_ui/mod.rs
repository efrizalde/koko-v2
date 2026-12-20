//! Onboarding + Welcome state for the shell (M5): the first-run
//! overlay (hero, agents, projects, preferences), the past-work
//! scan/import drivers, the Welcome empty states, and the
//! add-project folder picker (browse fallback).
//!
//! The gate lives in core ([`onboarding_gate`]); this module
//! feeds it shell facts, opens the flow, and drives the daemon
//! calls: `providers.list`/`providers.accounts.list` for tiles,
//! `sessions.scan_projects` + `sessions.import_all` for the
//! import (polled, since the link does not decode their
//! notifications yet), and settings writes through the settings
//! store for the default agent and preferences.

pub(crate) use std::collections::BTreeMap;

pub(crate) use exact_data_seam::{Answer, DataError, Store, Value};
pub(crate) use koko_core::onboarding::{
    AgentTile, AgentTileState, AgentTransient, DEFAULT_AGENT_SAVE_FAILED, HERO_CTA, HERO_HEADLINE,
    HERO_HINT, HERO_SECONDARY, HERO_SUBLINE, IMPORT_NO_CLIENT_ERROR, ImportMode, ImportRowState,
    OnboardingFinish, OnboardingFlow, OnboardingGate, OnboardingGateInputs, OnboardingScene,
    PREFS_HEADING, PREFS_SAVE_FAILED, PREFS_SUBLINE, ProjectCandidate, ProjectsScene,
    SCAN_NO_CLIENT_ERROR, ScanState, agents_can_continue, agents_continue_label,
    agents_status_line, build_agent_tiles, default_agent_kind, import_handoff_toast,
    onboarding_gate, prefs_permission_warning,
};
pub(crate) use koko_core::settings_model::{
    MaterialVariant, ProviderAccess, SystemTheme, WindowChoice,
};
pub(crate) use koko_protocol::composer::{AccountSummary, ProviderStatus};
pub(crate) use koko_protocol::methods;
pub(crate) use koko_protocol::model::is_free_chat_project;
pub(crate) use koko_protocol::projects::{ProjectsScanReposParams, ProjectsScanReposResult};
pub(crate) use koko_protocol::surfaces::{
    ProjectsAddParams, ProjectsBrowseParams, ProjectsBrowseResult,
};
pub(crate) use serde_json::{Value as Json, json};

pub(crate) use crate::settings_ui::{
    SettingsToast, arg_bool, arg_bool_opt, parse_permission_mode, theme_from_wire, theme_wire,
    window_from_wire, window_wire,
};
pub(crate) use crate::shapes::{self, ContractValue};
pub(crate) use crate::{Koko, RowEntry, arg_f64, arg_str, arg_str_opt};

mod events;
mod flow;
mod mutations;
mod state;
mod views;

#[cfg(test)]
mod tests;

pub use state::*;
pub use views::*;
