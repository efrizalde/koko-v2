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

/// Provider kinds are wire words: padding/casing must not
/// change tile matching (a disabled provider presenting as
/// ready is the sharp end).
fn kind_word(kind: &str) -> String {
    kind.trim().to_lowercase()
}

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
            // A blank-id row can never be picked or sent, so
            // it is not a usable catalog model either.
            !model.id.trim().is_empty()
            // Provider spellings are not case-normalized on the
            // wire; an "Apple" on-device model is still not a
            // usable catalog model.
                && !model
                .provider
                .as_deref()
                .is_some_and(|provider| provider.trim().eq_ignore_ascii_case("apple"))
                && !model.id.trim_start().to_lowercase().starts_with("apple")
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
        .filter(|account| kind_word(&account.provider.kind) == kind_word(kind))
        .collect();
    let signed_in = mine
        .iter()
        .any(|account| account.status == AccountStatus::SignedIn);
    let needs_models = MODEL_REQUIRED_KINDS.contains(&kind_word(kind).as_str());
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
            let status = statuses
                .iter()
                .find(|status| kind_word(&status.kind) == *kind);
            let transient = transients
                .iter()
                .find(|(key, _)| kind_word(key) == *kind)
                .map_or_else(AgentTransient::default, |(_, transient)| *transient);
            AgentTile {
                kind: (*kind).to_string(),
                label: crate::composer::provider_label(kind),
                state: agent_tile_state(
                    kind,
                    status,
                    accounts,
                    if disabled_providers
                        .iter()
                        .any(|entry| kind_word(entry) == *kind)
                    {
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
            // A blank host names no machine; padding is
            // not part of the name either.
            let host = host.trim();
            let host = if host.is_empty() {
                "this machine"
            } else {
                host
            };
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
        .and_then(|kind| {
            ready
                .iter()
                .find(|tile| kind_word(&tile.kind) == kind_word(kind))
                .copied()
        })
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
        && let Some(tile) = tiles.iter().find(|tile| {
            // A blank kind names no agent: a blank pick must
            // not match a blank tile and save as the default.
            !kind_word(picked).is_empty()
                && kind_word(&tile.kind) == kind_word(picked)
                && tile.state == AgentTileState::Ready
        })
    {
        return Some(tile.kind.trim().to_string());
    }
    tiles
        .iter()
        .find(|tile| tile.state == AgentTileState::Ready && !tile.kind.trim().is_empty())
        .map(|tile| tile.kind.trim().to_string())
}

/// Toast when saving the default agent fails.
pub const DEFAULT_AGENT_SAVE_FAILED: (&str, &str) = (
    "Couldn\u{2019}t save your default agent.",
    "Choose it in Settings \u{203a} General.",
);

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(kind: &str, state: AgentTileState) -> AgentTile {
        AgentTile {
            kind: kind.to_string(),
            label: crate::composer::provider_label(kind),
            state,
        }
    }

    #[test]
    fn status_line_with_nothing_ready() {
        // Still detecting: name the host being searched.
        let checking = [
            tile("claude-code", AgentTileState::Checking),
            tile("codex", AgentTileState::NotInstalled),
        ];
        assert_eq!(
            agents_status_line(&checking, "desk", None),
            "Looking for agents on desk\u{2026}"
        );
        assert!(!agents_can_continue(&checking));
        assert_eq!(agents_continue_label(&checking), "Continue");
        assert_eq!(default_agent_kind(&checking, None), None);
        // Checking outranks disabled in the empty line.
        let mixed = [
            tile("claude-code", AgentTileState::Disabled),
            tile("codex", AgentTileState::Checking),
        ];
        assert!(agents_status_line(&mixed, "desk", None).starts_with("Looking"));
        // Nothing ready and nothing checking: disabled agents
        // get the enable copy, the rest the install copy.
        let disabled = [tile("claude-code", AgentTileState::Disabled)];
        assert_eq!(
            agents_status_line(&disabled, "desk", None),
            "Enable or install an agent to continue. Click one to start."
        );
        let missing = [tile("claude-code", AgentTileState::NotInstalled)];
        assert_eq!(
            agents_status_line(&missing, "desk", None),
            "Install or sign in to an agent to continue. Click one to start."
        );
        // No tiles at all is the install copy, not a panic.
        assert_eq!(
            agents_status_line(&[], "desk", None),
            "Install or sign in to an agent to continue. Click one to start."
        );
    }

    #[test]
    fn status_line_with_one_ready_agent() {
        // One ready, several awaiting sign-in: the line names
        // only the first sign-in tile.
        let tiles = [
            tile("claude-code", AgentTileState::Ready),
            tile("codex", AgentTileState::SignIn),
            tile("cursor", AgentTileState::CheckSignIn),
        ];
        assert_eq!(
            agents_status_line(&tiles, "desk", None),
            "Claude Code is ready. Sign in to Codex to use them all, side by side."
        );
        // One ready, none awaiting sign-in.
        let solo = [
            tile("claude-code", AgentTileState::Ready),
            tile("codex", AgentTileState::NotInstalled),
        ];
        assert_eq!(
            agents_status_line(&solo, "desk", None),
            "Claude Code is ready. Add more agents anytime to use them side by side."
        );
        assert_eq!(agents_continue_label(&solo), "Continue");
    }

    #[test]
    fn status_line_with_several_ready_agents() {
        // Some ready: names join with commas and a final "and";
        // the default is the picked ready tile.
        let tiles = [
            tile("claude-code", AgentTileState::Ready),
            tile("codex", AgentTileState::Ready),
            tile("cursor", AgentTileState::Ready),
            tile("pi", AgentTileState::NotInstalled),
        ];
        assert_eq!(
            agents_status_line(&tiles, "desk", Some("codex")),
            "You can use Claude Code, Codex and Cursor side by side. \
             New chats start with Codex."
        );
        assert_eq!(agents_continue_label(&tiles), "Continue with 3 agents");
        assert_eq!(
            default_agent_kind(&tiles, Some("codex")).as_deref(),
            Some("codex")
        );
        // A picked tile that is not ready (or unknown) falls
        // back to the first ready tile, in status line and save.
        assert_eq!(
            default_agent_kind(&tiles, Some("pi")).as_deref(),
            Some("claude-code")
        );
        assert_eq!(
            default_agent_kind(&tiles, Some("nope")).as_deref(),
            Some("claude-code")
        );
        assert!(
            agents_status_line(&tiles, "desk", Some("pi"))
                .ends_with("New chats start with Claude Code.")
        );
        // Two ready join with a bare "and".
        let two = [
            tile("claude-code", AgentTileState::Ready),
            tile("codex", AgentTileState::Ready),
            tile("pi", AgentTileState::NotInstalled),
        ];
        assert_eq!(
            agents_status_line(&two, "desk", None),
            "You can use Claude Code and Codex side by side. \
             New chats start with Claude Code."
        );
        // Every tile ready gets the all-agents line.
        let all = [
            tile("claude-code", AgentTileState::Ready),
            tile("codex", AgentTileState::Ready),
        ];
        assert_eq!(
            agents_status_line(&all, "desk", Some("codex")),
            "All 2 agents are ready to use side by side. New chats start with Codex."
        );
    }

    #[test]
    fn tile_labels_cover_every_state() {
        let labels: Vec<&str> = [
            AgentTileState::Checking,
            AgentTileState::Ready,
            AgentTileState::SignIn,
            AgentTileState::CheckSignIn,
            AgentTileState::NoModels,
            AgentTileState::NotInstalled,
            AgentTileState::WaitingForBrowser,
            AgentTileState::Installing,
            AgentTileState::NeedsUpdate,
            AgentTileState::Disabled,
        ]
        .iter()
        .map(|state| state.label())
        .collect();
        assert_eq!(
            labels,
            [
                "Checking\u{2026}",
                "Ready",
                "Sign in",
                "Check sign-in",
                "No models",
                "Not installed",
                "Waiting for browser\u{2026}",
                "Installing\u{2026}",
                "Needs an update",
                "Disabled",
            ]
        );
        // Tile order is fixed and duplicate-free.
        let mut order = AGENT_TILE_ORDER.to_vec();
        order.sort_unstable();
        order.dedup();
        assert_eq!(order.len(), AGENT_TILE_ORDER.len());
    }

    #[test]
    fn padded_or_cased_kinds_still_match_tiles() {
        use koko_protocol::model::ProviderInstance;
        let status = ProviderStatus {
            kind: " codex ".to_string(),
            available: true,
            ..ProviderStatus::default()
        };
        let account = AccountSummary {
            provider: ProviderInstance {
                kind: "Codex".to_string(),
                instance: "default".to_string(),
            },
            status: AccountStatus::SignedIn,
            ..AccountSummary::default()
        };
        let tiles = build_agent_tiles(
            std::slice::from_ref(&status),
            &[account],
            &[],
            &std::collections::BTreeMap::new(),
        );
        let codex = tiles.iter().find(|tile| tile.kind == "codex").unwrap();
        assert_eq!(codex.state, AgentTileState::Ready);
        // A padded disabled entry disables; it must not
        // present as ready.
        let tiles = build_agent_tiles(
            &[status],
            &[],
            &[" codex ".to_string()],
            &std::collections::BTreeMap::new(),
        );
        let codex = tiles.iter().find(|tile| tile.kind == "codex").unwrap();
        assert_eq!(codex.state, AgentTileState::Disabled);
        // Picked kinds match padded/cased, saved canonical.
        let ready = [tile("codex", AgentTileState::Ready)];
        assert_eq!(
            default_agent_kind(&ready, Some(" Codex ")).as_deref(),
            Some("codex")
        );
    }

    #[test]
    fn blank_host_and_blank_kind_name_nothing() {
        // A blank/padded host falls back / trims in the
        // checking line instead of "Looking for agents on \u{2026}".
        let checking = [tile("codex", AgentTileState::Checking)];
        assert_eq!(
            agents_status_line(&checking, "  ", None),
            "Looking for agents on this machine\u{2026}"
        );
        assert_eq!(
            agents_status_line(&checking, " desk ", None),
            "Looking for agents on desk\u{2026}"
        );
        // A blank ready tile is not a saveable default, and
        // a blank pick does not match it; the first real
        // ready kind wins, trimmed.
        let tiles = [
            tile("  ", AgentTileState::Ready),
            tile(" codex ", AgentTileState::Ready),
        ];
        assert_eq!(
            default_agent_kind(&tiles, Some("")).as_deref(),
            Some("codex")
        );
        assert_eq!(default_agent_kind(&tiles, None).as_deref(), Some("codex"));
        assert_eq!(default_agent_kind(&tiles[..1], Some(" ")), None);
    }
}
