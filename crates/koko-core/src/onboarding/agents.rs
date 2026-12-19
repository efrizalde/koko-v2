//! Agents scene: tile order, tile state derivation, and the
//! continue/save copy for the onboarding agents step.

use koko_protocol::composer::{AccountStatus, AccountSummary, ProviderStatus};

/// Agent kinds onboarding tiles, in tile order.
pub const AGENT_TILE_ORDER: [&str; 7] = [
    "claude-code",
    "codex",
    "opencode",
    "cursor",
    "omp",
    "pi",
    "antigravity",
];

/// Kinds that need a model catalog to be ready.
const MODEL_REQUIRED_KINDS: [&str; 3] = ["omp", "opencode", "pi"];

/// One tile's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTileState {
    /// Detection in flight.
    Checking,
    /// Usable now.
    Ready,
    /// Installed, needs a sign-in.
    SignIn,
    /// Installed, sign-in state unknown.
    CheckSignIn,
    /// Signed in but no usable models.
    NoModels,
    /// Not on this machine.
    NotInstalled,
    /// Browser sign-in in flight.
    WaitingForBrowser,
    /// Installing.
    Installing,
    /// Installed but too old.
    NeedsUpdate,
    /// Disabled in settings.
    Disabled,
}

impl AgentTileState {
    /// Tile state label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking\u{2026}",
            Self::Ready => "Ready",
            Self::SignIn => "Sign in",
            Self::CheckSignIn => "Check sign-in",
            Self::NoModels => "No models",
            Self::NotInstalled => "Not installed",
            Self::WaitingForBrowser => "Waiting for browser\u{2026}",
            Self::Installing => "Installing\u{2026}",
            Self::NeedsUpdate => "Needs an update",
            Self::Disabled => "Disabled",
        }
    }

    /// Whether the tile's primary action is a sign-in.
    #[must_use]
    pub fn wants_sign_in(self) -> bool {
        matches!(self, Self::SignIn | Self::CheckSignIn)
    }
}

/// Transient per-agent activity the client tracks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct AgentTransient {
    /// Detection still running.
    pub checking: bool,
    /// A browser sign-in is in flight.
    pub signing_in: bool,
    /// An install is in flight.
    pub installing: bool,
    /// The installed version is too old.
    pub needs_update: bool,
}

/// One agent tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTile {
    /// Provider kind.
    pub kind: String,
    /// Display label.
    pub label: String,
    /// Tile state.
    pub state: AgentTileState,
}

fn countable_models(status: &ProviderStatus) -> usize {
    status
        .models
        .iter()
        .filter(|model| {
            model.provider.as_deref() != Some("apple")
                && !model.id.to_lowercase().starts_with("apple")
        })
        .count()
}

/// Whether the user has disabled a provider in settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderAvailability {
    /// Provider may be used.
    Enabled,
    /// Provider turned off in settings.
    Disabled,
}

/// Derives one tile's state from detection inputs.
#[must_use]
pub fn agent_tile_state(
    kind: &str,
    status: Option<&ProviderStatus>,
    accounts: &[AccountSummary],
    availability: ProviderAvailability,
    transient: AgentTransient,
) -> AgentTileState {
    if transient.checking {
        return AgentTileState::Checking;
    }
    let Some(status) = status else {
        return AgentTileState::Checking;
    };
    if availability == ProviderAvailability::Disabled {
        return AgentTileState::Disabled;
    }
    if transient.installing {
        return AgentTileState::Installing;
    }
    if transient.signing_in {
        return AgentTileState::WaitingForBrowser;
    }
    if !status.available {
        return if transient.needs_update {
            AgentTileState::NeedsUpdate
        } else {
            AgentTileState::NotInstalled
        };
    }
    let mine: Vec<&AccountSummary> = accounts
        .iter()
        .filter(|account| account.provider.kind == kind)
        .collect();
    let signed_in = mine
        .iter()
        .any(|account| account.status == AccountStatus::SignedIn);
    let needs_models = MODEL_REQUIRED_KINDS.contains(&kind);
    if signed_in {
        return if needs_models && countable_models(status) == 0 {
            AgentTileState::NoModels
        } else {
            AgentTileState::Ready
        };
    }
    // Local-catalog harnesses run without an account when they
    // report models.
    if needs_models && countable_models(status) > 0 {
        return AgentTileState::Ready;
    }
    if mine.iter().any(|account| {
        matches!(
            account.status,
            AccountStatus::NeedsSignIn | AccountStatus::SignedOut
        )
    }) {
        return AgentTileState::SignIn;
    }
    AgentTileState::CheckSignIn
}

/// Builds the seven tiles in order.
#[must_use]
pub fn build_agent_tiles(
    statuses: &[ProviderStatus],
    accounts: &[AccountSummary],
    disabled_providers: &[String],
    transients: &std::collections::BTreeMap<String, AgentTransient>,
) -> Vec<AgentTile> {
    AGENT_TILE_ORDER
        .iter()
        .map(|kind| {
            let status = statuses.iter().find(|status| status.kind == *kind);
            let transient = transients.get(*kind).copied().unwrap_or_default();
            AgentTile {
                kind: (*kind).to_string(),
                label: crate::composer::provider_label(kind),
                state: agent_tile_state(
                    kind,
                    status,
                    accounts,
                    if disabled_providers.iter().any(|entry| entry == kind) {
                        ProviderAvailability::Disabled
                    } else {
                        ProviderAvailability::Enabled
                    },
                    transient,
                ),
            }
        })
        .collect()
}

fn join_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        _ => match names.split_last() {
            Some((last, rest)) => format!("{} and {}", rest.join(", "), last),
            None => String::new(),
        },
    }
}

/// The status line under the tiles.
#[must_use]
pub fn agents_status_line(tiles: &[AgentTile], host: &str, default_kind: Option<&str>) -> String {
    let ready: Vec<&AgentTile> = tiles
        .iter()
        .filter(|tile| tile.state == AgentTileState::Ready)
        .collect();
    if ready.is_empty() {
        if tiles
            .iter()
            .any(|tile| tile.state == AgentTileState::Checking)
        {
            return format!("Looking for agents on {host}\u{2026}");
        }
        if tiles
            .iter()
            .any(|tile| tile.state == AgentTileState::Disabled)
        {
            return "Enable or install an agent to continue. Click one to start.".to_string();
        }
        return "Install or sign in to an agent to continue. Click one to start.".to_string();
    }
    let default_tile = default_kind
        .and_then(|kind| ready.iter().find(|tile| tile.kind == kind).copied())
        .unwrap_or(ready[0]);
    if ready.len() == 1 {
        let only = ready[0];
        let sign_in: Vec<&AgentTile> = tiles
            .iter()
            .filter(|tile| tile.state.wants_sign_in())
            .collect();
        if sign_in.len() == 1 {
            return format!(
                "{} is ready. Sign in to {} to use both, side by side.",
                only.label, sign_in[0].label
            );
        }
        if sign_in.len() > 1 {
            return format!(
                "{} is ready. Sign in to {} to use them all, side by side.",
                only.label, sign_in[0].label
            );
        }
        return format!(
            "{} is ready. Add more agents anytime to use them side by side.",
            only.label
        );
    }
    let names: Vec<String> = ready.iter().map(|tile| tile.label.clone()).collect();
    if ready.len() == tiles.len() {
        format!(
            "All {} agents are ready to use side by side. New chats start with {}.",
            ready.len(),
            default_tile.label
        )
    } else {
        format!(
            "You can use {} side by side. New chats start with {}.",
            join_names(&names),
            default_tile.label
        )
    }
}

/// Whether Continue is enabled (at least one ready agent).
#[must_use]
pub fn agents_can_continue(tiles: &[AgentTile]) -> bool {
    tiles.iter().any(|tile| tile.state == AgentTileState::Ready)
}

/// Continue label for the agents scene.
#[must_use]
pub fn agents_continue_label(tiles: &[AgentTile]) -> String {
    let ready = tiles
        .iter()
        .filter(|tile| tile.state == AgentTileState::Ready)
        .count();
    if ready <= 1 {
        "Continue".to_string()
    } else {
        format!("Continue with {ready} agents")
    }
}

/// The default agent Continue saves: the picked tile when it is
/// ready, else the first ready tile.
#[must_use]
pub fn default_agent_kind(tiles: &[AgentTile], picked: Option<&str>) -> Option<String> {
    if let Some(picked) = picked
        && tiles
            .iter()
            .any(|tile| tile.kind == picked && tile.state == AgentTileState::Ready)
    {
        return Some(picked.to_string());
    }
    tiles
        .iter()
        .find(|tile| tile.state == AgentTileState::Ready)
        .map(|tile| tile.kind.clone())
}

/// Toast when saving the default agent fails.
pub const DEFAULT_AGENT_SAVE_FAILED: (&str, &str) = (
    "Couldn\u{2019}t save your default agent.",
    "Choose it in Settings \u{203a} General.",
);
