use super::{
    Link, LinkOutput, Pending, ProviderRefresh, Stage, canonical_id, canonical_opt, canonical_owned,
};
use koko_protocol::methods;
use serde_json::json;

impl Link {
    /// Updates thread fields (title, pin, permission mode).
    pub fn update_thread(
        &mut self,
        params: &koko_protocol::composer::ThreadsUpdateParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(&params.thread_id) else {
            return out;
        };
        let mut params = params.clone();
        params.thread_id = thread_id.to_string();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(&params)
        {
            self.call(
                &mut out,
                Pending::UpdateThread {
                    thread_id: params.thread_id.clone(),
                },
                methods::threads::UPDATE,
                value,
            );
        }
        out
    }

    /// Reads the thread's next-message target state.
    pub fn target_get(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::TargetGet {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::TARGET_GET,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Sets the thread's next-message target.
    pub fn target_set(
        &mut self,
        params: &koko_protocol::composer::ThreadTargetParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        // A blank kind names no harness to target, as on
        // create/catalog; it must not reach the daemon as
        // an empty provider the thread then resolves to.
        let (Some(thread_id), Some(kind)) = (
            canonical_id(&params.thread_id),
            canonical_id(&params.target.provider.kind),
        ) else {
            return out;
        };
        let mut params = params.clone();
        params.thread_id = thread_id.to_string();
        params.target.provider.kind = kind.to_string();
        params.target.provider.instance = params.target.provider.instance.trim().to_string();
        canonical_owned(&mut params.target.model);
        canonical_owned(&mut params.target.effort);
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(&params)
        {
            self.call(
                &mut out,
                Pending::TargetSet {
                    thread_id: params.thread_id.clone(),
                },
                methods::threads::TARGET_SET,
                value,
            );
        }
        out
    }

    /// Applies a pending permission-mode change.
    pub fn permissions_apply(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::PermissionsApply {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::PERMISSIONS_APPLY,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Loads provider statuses + catalogs.
    pub fn providers_list(
        &mut self,
        project_id: Option<&str>,
        refresh: ProviderRefresh,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::ProvidersListParams {
                project_id: canonical_opt(project_id).map(str::to_string),
                force_refresh: refresh == ProviderRefresh::Forced,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ProvidersList,
                    methods::providers::LIST,
                    value,
                );
            }
        }
        out
    }

    /// Resolves one account's catalog.
    pub fn accounts_catalog(
        &mut self,
        provider: &koko_protocol::model::ProviderInstance,
        project_id: Option<&str>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        // A blank kind names no provider whose catalog
        // could resolve; padding is not part of the kind
        // or instance the answer is matched against.
        let Some(kind) = canonical_id(&provider.kind) else {
            return out;
        };
        let mut provider = provider.clone();
        provider.kind = kind.to_string();
        provider.instance = provider.instance.trim().to_string();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::AccountsCatalogParams {
                provider: provider.clone(),
                project_id: canonical_opt(project_id).map(str::to_string),
                force_refresh: false,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::AccountsCatalog { provider },
                    methods::providers::ACCOUNTS_CATALOG,
                    value,
                );
            }
        }
        out
    }

    /// Loads configured accounts.
    pub fn accounts_list(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::AccountsListParams::default();
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::AccountsList,
                    methods::providers::ACCOUNTS_LIST,
                    value,
                );
            }
        }
        out
    }

    /// Fuzzy file search for @mentions (echoes `query` back).
    pub fn files_search(
        &mut self,
        project_id: &str,
        query: &str,
        thread_id: Option<&str>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(project_id) = canonical_id(project_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::FilesSearchParams {
                project_id: project_id.to_string(),
                query: query.to_string(),
                limit: 30,
                thread_id: canonical_opt(thread_id).map(str::to_string),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::FilesSearch {
                        query: query.to_string(),
                    },
                    methods::files::SEARCH,
                    value,
                );
            }
        }
        out
    }

    /// Skills for one project/provider (`key` echoes back so the
    /// caller can drop stale answers).
    pub fn skills_list(
        &mut self,
        key: &str,
        params: &koko_protocol::composer::SkillsListParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(key), Some(project_id), Some(provider)) = (
            canonical_id(key),
            canonical_id(&params.project_id),
            canonical_id(&params.provider),
        ) else {
            return out;
        };
        let mut params = params.clone();
        params.project_id = project_id.to_string();
        params.provider = provider.to_string();
        canonical_owned(&mut params.instance);
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(&params)
        {
            self.call(
                &mut out,
                Pending::SkillsList {
                    key: key.to_string(),
                },
                methods::skills::LIST,
                value,
            );
        }
        out
    }

    /// Project-scoped thread search for @mentions.
    pub fn search_threads_scoped(&mut self, project_id: &str, query: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(project_id) = canonical_id(project_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsSearchParams {
                project_id: Some(project_id.to_string()),
                all_projects: false,
                query: Some(query.to_string()),
                include_archived: false,
                cursor: None,
                limit: 20,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::MentionSearch {
                        query: query.to_string(),
                    },
                    methods::threads::SEARCH,
                    value,
                );
            }
        }
        out
    }

    /// Branch list for the draft checkout chip.
    pub fn git_branches(&mut self, project_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(project_id) = canonical_id(project_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::GitBranchesParams {
                project_id: project_id.to_string(),
                repo: None,
                fetch: false,
                include_remote: false,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::GitBranches {
                        project_id: project_id.to_string(),
                    },
                    methods::git::BRANCHES,
                    value,
                );
            }
        }
        out
    }

    /// Skips the rest of a worktree seeding step.
    pub fn workspace_skip(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::WorkspaceSkip {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::WORKSPACE_SKIP,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Compacts the thread's context (`/compact`).
    pub fn compact(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Compact {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::COMPACT,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Starts a fresh provider session (`/clear`).
    pub fn session_clear(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::SessionClear {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::SESSION_CLEAR,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }
}
