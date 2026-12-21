//! Completion ranking and menu items for slash commands,
//! skills, and `@` mentions.

use koko_protocol::composer::{ProviderCommand, SkillInfo, SkillScope};

use super::commands::{LocalCommand, native_command_specs, provider_label};
use super::draft::{ComposerDraft, DraftRefs};
use super::tokens::{AtFilter, find_token};
use crate::find::CaseSensitivity;

/// Subsequence fuzzy score; None when `query` does not match.
/// Prefix and word-boundary hits score highest, gaps cost.
#[must_use]
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let q: Vec<char> = query.to_lowercase().chars().collect();
    let c: Vec<char> = candidate.chars().collect();
    // Lowercase form paired with its source character:
    // lowercasing can expand one character into several ('İ'
    // -> 'i' + combining dot), so positions in the lowercase
    // form do not index the original.
    let cl: Vec<(char, usize)> = c
        .iter()
        .enumerate()
        .flat_map(|(index, ch)| ch.to_lowercase().map(move |lower| (lower, index)))
        .collect();
    let mut qi = 0;
    let mut score: i64 = 0;
    let mut prev_match: Option<usize> = None;
    for (ci, (ch, source)) in cl.iter().enumerate() {
        if qi >= q.len() {
            break;
        }
        if *ch == q[qi] {
            let mut add = 10;
            let first_of_source = ci == 0 || cl[ci - 1].1 != *source;
            if *source == 0 && first_of_source {
                add += 30;
            } else if first_of_source && !c[source - 1].is_alphanumeric() {
                add += 20;
            }
            if prev_match == Some(ci.wrapping_sub(1)) {
                add += 15;
            }
            if c[*source] == q[qi] {
                add += 2;
            }
            score += add;
            prev_match = Some(ci);
            qi += 1;
        } else if prev_match.is_some() {
            score -= 1;
        }
    }
    if qi == q.len() {
        Some(score - i64::try_from(c.len()).unwrap_or(i64::MAX) / 8)
    } else {
        None
    }
}

/// What picking a completion row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionAction {
    /// Insert `@path` + register the file.
    File {
        /// Project-relative path.
        path: String,
    },
    /// Insert a thread token + register the reference.
    Thread {
        /// Referenced thread id.
        thread_id: String,
        /// Referenced title.
        title: String,
        /// Referenced project id.
        project_id: Option<String>,
        /// Referenced project name (token disambiguation).
        project_name: String,
    },
    /// Insert `$name` (catalog-backed).
    Skill {
        /// Skill name.
        name: String,
        /// Skill path.
        path: String,
    },
    /// Insert `@Name` (catalog-backed plugin).
    Plugin {
        /// Plugin name.
        name: String,
        /// Plugin path.
        path: String,
        /// Display name.
        display_name: Option<String>,
    },
    /// Insert `@label` for a draft attachment.
    Attachment {
        /// Attachment label.
        label: String,
    },
    /// Insert `/invocation ` as literal text.
    NativeCommand {
        /// Raw invocation name.
        invocation: String,
    },
    /// Delete the trigger text and run the local handler.
    LocalCommand(LocalCommand),
    /// Remove an already-attached token (toggle off).
    RemoveToken {
        /// Token text to remove.
        token: String,
    },
}

/// One completion row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// Section label (`Files`, `Threads`, `Skills`, ...).
    pub section: String,
    /// Row title.
    pub title: String,
    /// Muted one-line detail.
    pub detail: String,
    /// Trailing column (project / scope / `/name`).
    pub trailing: String,
    /// Icon role for the shell.
    pub icon: &'static str,
    /// Pick behavior.
    pub action: CompletionAction,
    /// Already in the draft (check + tint; pick toggles off).
    pub attached: bool,
}

/// One thread candidate for `@` mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCandidate {
    /// Thread id.
    pub thread_id: String,
    /// Title.
    pub title: String,
    /// Latest-reply snippet, when known.
    pub snippet: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning project name (trailing column).
    pub project_name: String,
}

const AT_KIND_CAP: usize = 3;
const COMMAND_CAP: usize = 16;

fn skill_rank(query: &str, item: &SkillInfo) -> Option<i64> {
    // Padding is not part of a name: a padded spelling
    // must not lose the start-of-name bonus.
    let by_name = fuzzy_score(query, item.name.trim());
    let by_display = item
        .display_name
        .as_deref()
        .and_then(|d| fuzzy_score(query, d.trim()));
    let best = match (by_name, by_display) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if best.is_some() {
        return best;
    }
    item.description
        .as_deref()
        .and_then(|d| fuzzy_score(query, d))
        .map(|s| s - 40)
}

fn skill_scope_label(item: &SkillInfo) -> &'static str {
    match item.scope {
        SkillScope::Project => "Project",
        SkillScope::Repo => "Repo",
        SkillScope::User => "User",
        SkillScope::System => "System",
        SkillScope::Admin => "Admin",
        SkillScope::App => "App",
        SkillScope::Plugin => "Plugin",
        SkillScope::Other => "Skill",
    }
}

/// Whether a skill was listed from another agent's folder:
/// a null/blank/false `home` names no other agent.
fn skill_is_other_agent(item: &SkillInfo) -> bool {
    match &item.home {
        None | Some(serde_json::Value::Null | serde_json::Value::Bool(false)) => false,
        Some(serde_json::Value::String(home)) => !home.trim().is_empty(),
        Some(_) => true,
    }
}

fn skill_item(item: &SkillInfo, section: &str) -> CompletionItem {
    CompletionItem {
        section: section.to_string(),
        // A blank display name falls back to the invocation
        // name, like `plugin_aliases`; padding is not title.
        title: item
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| item.name.trim())
            .to_string(),
        detail: item
            .description
            .as_deref()
            .map_or("", str::trim)
            .to_string(),
        trailing: if item
            .plugin
            .as_deref()
            .is_some_and(|plugin| !plugin.trim().is_empty())
        {
            "Plugin".to_string()
        } else {
            skill_scope_label(item).to_string()
        },
        icon: "skill",
        action: CompletionAction::Skill {
            name: item.name.trim().to_string(),
            path: item.path.trim().to_string(),
        },
        attached: false,
    }
}

/// `$` completion: enabled skills ranked by fuzzy match, the
/// agent's own first, other agents' in their own group. ACP
/// synthetic skills merge ahead of the catalog.
#[must_use]
pub fn skill_items(
    query: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
) -> Vec<CompletionItem> {
    let mut own: Vec<(i64, &SkillInfo)> = Vec::new();
    let mut other: Vec<(i64, &SkillInfo)> = Vec::new();
    // Synthetic skills merge ahead of the catalog: the same
    // skill (name + path) listed by both is one row, and the
    // synthetic spelling wins.
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for item in synthetic.iter().chain(skills.iter()) {
        // A blank invocation name can never be picked or
        // tokenized; it must not occupy a completion row.
        if !item.enabled || item.scope == SkillScope::Plugin || item.name.trim().is_empty() {
            continue;
        }
        let Some(score) = skill_rank(query, item) else {
            continue;
        };
        let key = (item.name.trim(), item.path.trim());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if skill_is_other_agent(item) {
            other.push((score, item));
        } else {
            own.push((score, item));
        }
    }
    // Tied scores order by trimmed name, then path (the
    // skill identity), never daemon order — as the plugin
    // lane already does.
    let by_score = |a: &(i64, &SkillInfo), b: &(i64, &SkillInfo)| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.trim().cmp(b.1.name.trim()))
            .then_with(|| a.1.path.trim().cmp(b.1.path.trim()))
    };
    own.sort_by(by_score);
    other.sort_by(by_score);
    let mut out: Vec<CompletionItem> = own.iter().map(|(_, i)| skill_item(i, "Skills")).collect();
    out.extend(other.iter().map(|(_, i)| skill_item(i, "Other agents")));
    out
}

/// Scored skill rows (own group then other-agents), for the `/`
/// list's group ranking.
fn skill_items_scored(
    query: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
) -> Vec<(i64, CompletionItem)> {
    let mut own: Vec<(i64, &SkillInfo)> = Vec::new();
    let mut other: Vec<(i64, &SkillInfo)> = Vec::new();
    // Synthetic skills merge ahead of the catalog: the same
    // skill (name + path) listed by both is one row, and the
    // synthetic spelling wins.
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for item in synthetic.iter().chain(skills.iter()) {
        // A blank invocation name can never be picked or
        // tokenized; it must not occupy a completion row.
        if !item.enabled || item.scope == SkillScope::Plugin || item.name.trim().is_empty() {
            continue;
        }
        let Some(score) = skill_rank(query, item) else {
            continue;
        };
        let key = (item.name.trim(), item.path.trim());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if skill_is_other_agent(item) {
            other.push((score, item));
        } else {
            own.push((score, item));
        }
    }
    // Tied scores order by trimmed name, then path (the
    // skill identity), never daemon order — as the plugin
    // lane already does.
    let by_score = |a: &(i64, &SkillInfo), b: &(i64, &SkillInfo)| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.trim().cmp(b.1.name.trim()))
            .then_with(|| a.1.path.trim().cmp(b.1.path.trim()))
    };
    own.sort_by(by_score);
    other.sort_by(by_score);
    let mut out: Vec<(i64, CompletionItem)> = own
        .iter()
        .map(|(s, i)| (*s, skill_item(i, "Skills")))
        .collect();
    out.extend(
        other
            .iter()
            .map(|(s, i)| (*s, skill_item(i, "Other agents"))),
    );
    out
}

/// Context the `/` list depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct CommandContext {
    /// Draft surface (no thread yet).
    pub draft: bool,
    /// Free chat (no project).
    pub free_chat: bool,
    /// `/compact` applies.
    pub can_compact: bool,
    /// `/clear` applies (daemon feature + not a subagent).
    pub can_clear: bool,
}

/// Whether completion runs in a free chat or a project thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatScope {
    /// No project: a free chat.
    Free,
    /// Inside a project thread.
    Project,
}

fn local_row(query: &str, scope: ChatScope, cmd: LocalCommand) -> Option<(i64, CompletionItem)> {
    fuzzy_score(query, cmd.name()).map(|score| {
        (
            score,
            CompletionItem {
                section: "Commands".to_string(),
                title: cmd.label().to_string(),
                detail: cmd.hint(scope).to_string(),
                trailing: format!("/{}", cmd.name()),
                icon: local_command_icon(cmd),
                action: CompletionAction::LocalCommand(cmd),
                attached: false,
            },
        )
    })
}

/// Which rows the `/` completion menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandScope {
    /// Local/native commands plus skills.
    All,
    /// Skills only (the `$` trigger).
    SkillsOnly,
}

/// `/` completion: local commands in fixed order, native
/// commands filtered/renamed, skills merged; with a query,
/// commands and skills rank together (cap 16), the
/// better-matching group first.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn command_items(
    query: &str,
    ctx: CommandContext,
    native: &[ProviderCommand],
    provider_kind: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
    scope: CommandScope,
) -> Vec<CompletionItem> {
    let mut command_rows: Vec<(i64, CompletionItem)> = Vec::new();
    if scope == CommandScope::All {
        let locals: Vec<LocalCommand> = if ctx.draft {
            vec![
                LocalCommand::Resume,
                LocalCommand::Sessions,
                LocalCommand::Attach,
                LocalCommand::Settings,
                LocalCommand::Usage,
            ]
        } else {
            let mut v = vec![LocalCommand::Resume, LocalCommand::Sessions];
            if ctx.can_compact {
                v.push(LocalCommand::Compact);
            }
            if ctx.can_clear {
                v.push(LocalCommand::Clear);
            }
            v
        };
        for cmd in locals {
            if let Some(row) = local_row(
                query,
                if ctx.free_chat {
                    ChatScope::Free
                } else {
                    ChatScope::Project
                },
                cmd,
            ) {
                command_rows.push(row);
            }
        }
        if !ctx.draft {
            for spec in native_command_specs(native, provider_kind) {
                if let Some(score) = fuzzy_score(query, &spec.name) {
                    command_rows.push((
                        score,
                        CompletionItem {
                            section: "Commands".to_string(),
                            title: spec.label.clone(),
                            // No dangling separator when the
                            // provider or description is blank.
                            detail: [
                                provider_label(provider_kind),
                                spec.description.trim().to_string(),
                            ]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · "),
                            trailing: format!("/{}", spec.name),
                            icon: "command",
                            action: CompletionAction::NativeCommand {
                                invocation: spec.invocation.clone(),
                            },
                            attached: false,
                        },
                    ));
                }
            }
            for cmd in [
                LocalCommand::New,
                LocalCommand::Reconnect,
                LocalCommand::Stop,
                LocalCommand::Activity,
                LocalCommand::Agents,
                LocalCommand::Attach,
                LocalCommand::Terminal,
            ] {
                if let Some(row) = local_row(
                    query,
                    if ctx.free_chat {
                        ChatScope::Free
                    } else {
                        ChatScope::Project
                    },
                    cmd,
                ) {
                    command_rows.push(row);
                }
            }
            if !ctx.free_chat {
                for cmd in [
                    LocalCommand::Changes,
                    LocalCommand::Files,
                    LocalCommand::Environment,
                    LocalCommand::PullRequest,
                ] {
                    if let Some(row) = local_row(
                        query,
                        if ctx.free_chat {
                            ChatScope::Free
                        } else {
                            ChatScope::Project
                        },
                        cmd,
                    ) {
                        command_rows.push(row);
                    }
                }
            }
            for cmd in [
                LocalCommand::Archive,
                LocalCommand::Settings,
                LocalCommand::Usage,
            ] {
                if let Some(row) = local_row(
                    query,
                    if ctx.free_chat {
                        ChatScope::Free
                    } else {
                        ChatScope::Project
                    },
                    cmd,
                ) {
                    command_rows.push(row);
                }
            }
        }
    }
    let skill_rows = skill_items_scored(query, skills, synthetic);
    if query.is_empty() && scope == CommandScope::All {
        // Fixed order: local commands (with natives interleaved),
        // then skills. The popover scrolls; no rank cap applies.
        let mut out: Vec<CompletionItem> = command_rows.into_iter().map(|(_, item)| item).collect();
        out.extend(skill_rows.into_iter().map(|(_, item)| item));
        return out;
    }
    let best_command = command_rows
        .iter()
        .map(|(s, _)| *s)
        .max()
        .unwrap_or(i64::MIN);
    let best_skill = skill_rows.iter().map(|(s, _)| *s).max().unwrap_or(i64::MIN);
    let mut commands: Vec<CompletionItem> = {
        let mut rows = command_rows;
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        rows.into_iter().map(|(_, item)| item).collect()
    };
    let mut skills_sorted: Vec<CompletionItem> =
        skill_rows.into_iter().map(|(_, item)| item).collect();
    let skills_first = scope == CommandScope::SkillsOnly || best_skill > best_command;
    let mut out = if skills_first {
        skills_sorted.append(&mut commands);
        skills_sorted
    } else {
        commands.extend(skills_sorted);
        commands
    };
    out.truncate(COMMAND_CAP);
    out
}

fn local_command_icon(cmd: LocalCommand) -> &'static str {
    match cmd {
        LocalCommand::Resume | LocalCommand::Sessions => "history",
        LocalCommand::Attach => "attach",
        LocalCommand::Settings => "settings",
        LocalCommand::Usage => "chart",
        LocalCommand::Stop => "stop",
        LocalCommand::New => "compose",
        LocalCommand::Archive => "archive",
        LocalCommand::Terminal => "terminal",
        LocalCommand::Files => "folder",
        LocalCommand::PullRequest => "branch",
        _ => "command",
    }
}

/// `@` completion: attached group first (toggle off on pick),
/// then Threads / Files / Plugins sections. Under All each
/// kind caps at 3 rows; a filter shows its kind in full.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn mention_items(
    query: &str,
    filter: AtFilter,
    files: &[String],
    threads: &[ThreadCandidate],
    skills: &[SkillInfo],
    draft: &ComposerDraft,
    refs: &DraftRefs,
) -> Vec<CompletionItem> {
    let mut out: Vec<CompletionItem> = Vec::new();
    // One attached row per token: duplicate attachments or
    // thread refs naming the same token toggle the same
    // text, so a second row is a phantom.
    let mut attached_tokens: Vec<String> = Vec::new();
    // Attached group: items already in the draft lead.
    for attachment in &draft.attachments {
        // A blank label tokenizes every bare `@`; it is not
        // an attached row. Padding is not part of the label.
        if attachment.label.trim().is_empty() {
            continue;
        }
        let token = format!("@{}", attachment.label.trim());
        let in_text = !find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty();
        if in_text && !attached_tokens.contains(&token) {
            attached_tokens.push(token.clone());
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: attachment.chip_title().to_string(),
                detail: token.clone(),
                trailing: attachment.label.trim().to_string(),
                icon: if attachment.is_image() {
                    "image"
                } else {
                    "file"
                },
                action: CompletionAction::RemoveToken { token },
                attached: true,
            });
        }
    }
    for r in &refs.thread_refs {
        if r.token.trim().is_empty() || r.thread_id.trim().is_empty() {
            continue;
        }
        // Padding is not part of the token: a padded ref
        // toggles the trimmed token in the text, once.
        let token = r.token.trim().to_string();
        if !find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty()
            && !attached_tokens.contains(&token)
        {
            attached_tokens.push(token.clone());
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: if r.title.trim().is_empty() {
                    "Untitled".to_string()
                } else {
                    r.title.trim().to_string()
                },
                detail: String::new(),
                trailing: String::new(),
                icon: "thread",
                action: CompletionAction::RemoveToken { token },
                attached: true,
            });
        }
    }
    for path in &refs.file_paths {
        if path.trim().is_empty() {
            continue;
        }
        // Padding is not part of the path: a padded ref
        // toggles the trimmed token in the text, once.
        let path = path.trim();
        let token = format!("@{path}");
        if !find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty()
            && !attached_tokens.contains(&token)
        {
            attached_tokens.push(token.clone());
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: path.to_string(),
                detail: String::new(),
                trailing: String::new(),
                icon: "file",
                action: CompletionAction::RemoveToken { token },
                attached: true,
            });
        }
    }
    let cap = |n: usize| {
        if filter == AtFilter::All {
            n.min(AT_KIND_CAP)
        } else {
            n
        }
    };
    if matches!(filter, AtFilter::All | AtFilter::Threads) {
        // A blank thread id can never be picked, and a
        // duplicated candidate is one row; neither must
        // occupy one of the capped rows.
        let mut seen_threads: Vec<&str> = Vec::new();
        for candidate in threads
            .iter()
            .filter(|c| !c.thread_id.trim().is_empty())
            .filter(|c| {
                let id = c.thread_id.trim();
                if seen_threads.contains(&id) {
                    false
                } else {
                    seen_threads.push(id);
                    true
                }
            })
            .take(cap(threads.len()))
        {
            out.push(CompletionItem {
                section: "Threads".to_string(),
                title: if candidate.title.trim().is_empty() {
                    "Untitled".to_string()
                } else {
                    candidate.title.trim().to_string()
                },
                detail: candidate.snippet.trim().to_string(),
                trailing: candidate.project_name.trim().to_string(),
                icon: "thread",
                action: CompletionAction::Thread {
                    thread_id: candidate.thread_id.trim().to_string(),
                    title: candidate.title.trim().to_string(),
                    project_id: candidate
                        .project_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string),
                    project_name: candidate.project_name.trim().to_string(),
                },
                attached: false,
            });
        }
    }
    if matches!(filter, AtFilter::All | AtFilter::Files) {
        let mut seen_files: Vec<&str> = Vec::new();
        for path in files
            .iter()
            .filter(|path| !path.trim().is_empty())
            .filter(|path| {
                // A padded copy of a path is the same file
                // row, offered under its trimmed spelling.
                let key = path.trim();
                if seen_files.contains(&key) {
                    false
                } else {
                    seen_files.push(key);
                    true
                }
            })
            .take(cap(files.len()))
        {
            out.push(CompletionItem {
                section: "Files".to_string(),
                title: path.trim().to_string(),
                detail: String::new(),
                trailing: String::new(),
                icon: "file",
                action: CompletionAction::File {
                    path: path.trim().to_string(),
                },
                attached: false,
            });
        }
        // Draft attachments are @-addressable too, one row
        // per label.
        let mut seen_labels: Vec<&str> = Vec::new();
        for attachment in &draft.attachments {
            if attachment.label.trim().is_empty() || seen_labels.contains(&attachment.label.trim())
            {
                continue;
            }
            seen_labels.push(attachment.label.trim());
            let token = format!("@{}", attachment.label.trim());
            if find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty()
                && fuzzy_score(query, attachment.label.trim()).is_some()
            {
                out.push(CompletionItem {
                    section: "Files".to_string(),
                    title: attachment.chip_title().to_string(),
                    detail: token,
                    trailing: attachment.label.trim().to_string(),
                    icon: if attachment.is_image() {
                        "image"
                    } else {
                        "file"
                    },
                    action: CompletionAction::Attachment {
                        label: attachment.label.trim().to_string(),
                    },
                    attached: false,
                });
            }
        }
    }
    if matches!(filter, AtFilter::All | AtFilter::Plugins) {
        let mut plugins: Vec<(i64, &SkillInfo)> = skills
            .iter()
            .filter(|s| s.enabled && s.scope == SkillScope::Plugin && !s.name.trim().is_empty())
            .filter_map(|s| skill_rank(query, s).map(|score| (score, s)))
            .collect();
        // Tied scores order by name, then path (the plugin
        // identity), never daemon order.
        plugins.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name.trim().cmp(b.1.name.trim()))
                .then_with(|| a.1.path.trim().cmp(b.1.path.trim()))
        });
        let mut seen_plugins: Vec<(&str, &str)> = Vec::new();
        for (_, item) in plugins
            .iter()
            .filter(|(_, item)| {
                let key = (item.name.trim(), item.path.trim());
                if seen_plugins.contains(&key) {
                    false
                } else {
                    seen_plugins.push(key);
                    true
                }
            })
            .take(cap(plugins.len()))
        {
            out.push(CompletionItem {
                section: "Plugins".to_string(),
                // Like skill rows: a blank display name falls
                // back to the invocation name.
                title: item
                    .display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| item.name.trim())
                    .to_string(),
                detail: item
                    .description
                    .as_deref()
                    .map_or("", str::trim)
                    .to_string(),
                trailing: "Plugin".to_string(),
                icon: "plugin",
                action: CompletionAction::Plugin {
                    name: item.name.trim().to_string(),
                    path: item.path.trim().to_string(),
                    display_name: item
                        .display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string),
                },
                attached: false,
            });
        }
    }
    out
}
