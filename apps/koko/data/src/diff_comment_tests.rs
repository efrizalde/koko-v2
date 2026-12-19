use super::*;

#[test]
fn diff_comments_append_below_existing_draft() {
    let mut koko = Koko::default();
    let key = koko.composer_key();
    koko.set_draft_text(&key, "look at this".to_string(), 12);
    koko.append_diff_comments(&[
        koko_core::dock::DiffComment {
            path: "src/lib.rs".into(),
            line: 42,
            side: "RIGHT".into(),
            body: "why?".into(),
        },
        koko_core::dock::DiffComment {
            path: "src/main.rs".into(),
            line: 7,
            side: "LEFT".into(),
            body: "removed".into(),
        },
    ]);
    let text = &koko.composer.drafts[&key].text;
    assert_eq!(
        text,
        "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs:7 (LEFT)\nremoved\n"
    );
    assert!(koko.composer.persist_dirty);
}

fn comment(path: &str, line: u32, side: &str, body: &str) -> koko_core::dock::DiffComment {
    koko_core::dock::DiffComment {
        path: path.into(),
        line,
        side: side.into(),
        body: body.into(),
    }
}

#[test]
fn git_graph_pages_append_and_gate_load_more() {
    let page = |hashes: &[&str], has_more: bool| koko_protocol::projects::GitLogResult {
        commits: hashes
            .iter()
            .map(|h| koko_protocol::projects::GitLogEntry {
                hash: (*h).to_string(),
                ..Default::default()
            })
            .collect(),
        branch: Some("main".to_string()),
        has_more,
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        git_graph_query: "fix".to_string(),
        ..Koko::default()
    };
    // Legacy first page (no recorded params): no load-more,
    // even though the daemon says more exist.
    koko.m8
        .fold_git_log("t1".to_string(), page(&["a", "b"], true));
    assert!(!koko.git_graph_can_load_more());
    // Graph fetch records params; first page folds, footer
    // offers the next page for the same thread+query.
    koko.m8
        .begin_git_log(projects::git_log_params("t1", "fix"))
        .unwrap();
    assert!(!koko.git_graph_can_load_more(), "page in flight");
    koko.m8
        .fold_git_log("t1".to_string(), page(&["a", "b"], true));
    assert!(koko.git_graph_can_load_more());
    // Query edited since the fetch: no paging the old
    // search under new text.
    koko.git_graph_query = "other".to_string();
    assert!(!koko.git_graph_can_load_more());
    koko.git_graph_query = "fix".to_string();
    // Next page appends deduped; stale offset and other
    // threads drop whole.
    koko.m8.git_log_next_page().unwrap();
    assert!(!koko.git_graph_can_load_more(), "page in flight");
    assert!(koko.fold_git_log_page_event("t1".to_string(), 2, page(&["b", "c"], true)));
    let hashes: Vec<&str> = koko
        .m8
        .git_log
        .as_ref()
        .unwrap()
        .1
        .commits
        .iter()
        .map(|c| c.hash.as_str())
        .collect();
    assert_eq!(hashes, ["a", "b", "c"]);
    assert!(koko.git_graph_can_load_more());
    assert!(!koko.fold_git_log_page_event("t1".to_string(), 2, page(&["x"], true)));
    assert!(!koko.fold_git_log_page_event("t2".to_string(), 4, page(&["x"], true)));
    // Failure clears loading but keeps the affordance, so
    // the same page retries.
    koko.m8.git_log_next_page().unwrap();
    koko.m8.git_log_page_failed();
    koko.git_graph_loading = false;
    assert!(koko.git_graph_can_load_more());
    // Last page: affordance closes.
    koko.m8.git_log_next_page().unwrap();
    assert!(koko.fold_git_log_page_event("t1".to_string(), 4, page(&["d"], false)));
    assert!(!koko.git_graph_can_load_more());
}

#[test]
fn dock_history_records_its_query_for_paging() {
    let page = |hashes: &[&str], has_more: bool| koko_protocol::projects::GitLogResult {
        commits: hashes
            .iter()
            .map(|h| koko_protocol::projects::GitLogEntry {
                hash: (*h).to_string(),
                ..Default::default()
            })
            .collect(),
        branch: Some("main".to_string()),
        has_more,
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        git_graph_query: "fix".to_string(),
        ..Koko::default()
    };
    // Graph search folds, next page goes in flight, then
    // the dock history fetch supersedes it and records
    // its own unsearched params.
    koko.m8
        .begin_git_log(projects::git_log_params("t1", "fix"))
        .unwrap();
    koko.m8
        .fold_git_log("t1".to_string(), page(&["a", "b"], true));
    koko.m8.git_log_next_page().unwrap();
    let dock = koko
        .m8
        .begin_git_log(projects::dock_git_log_params("t1"))
        .unwrap();
    assert_eq!(dock.method, "git.log");
    assert_eq!(dock.params["limit"], projects::DOCK_GIT_LOG_LIMIT);
    assert!(dock.params.get("query").is_none());
    // The superseded graph page drops on offset; the dock
    // first page folds and seeds paging.
    assert!(!koko.fold_git_log_page_event("t1".to_string(), 2, page(&["x"], true)));
    koko.m8
        .fold_git_log("t1".to_string(), page(&["a", "b", "c"], true));
    // Graph search text still says "fix": the footer must
    // not page the dock's unsearched query under it.
    assert!(!koko.git_graph_can_load_more());
    // Search cleared: load-more pages the recorded dock
    // query at the raw fetched offset, same page size.
    koko.git_graph_query.clear();
    assert!(koko.git_graph_can_load_more());
    let next = koko.m8.git_log_next_page().unwrap();
    assert_eq!(next.params["offset"], 3);
    assert_eq!(next.params["limit"], projects::DOCK_GIT_LOG_LIMIT);
    assert!(next.params.get("query").is_none());
    assert!(next.params.get("all_branches").is_none());
    assert!(koko.fold_git_log_page_event("t1".to_string(), 3, page(&["c", "d"], false)));
    assert!(!koko.git_graph_can_load_more());
}

#[test]
fn thread_find_pages_append_and_drop_stale() {
    let page = |seqs: &[i64], truncated: bool| -> koko_protocol::projects::ThreadsFindResult {
        serde_json::from_value(json!({
            "hits": seqs.iter().map(|seq| json!({
                "seq": seq, "part": "tool_output",
                "item_id": format!("m{seq}"), "offset": 0,
                "length": 1, "snippet": "x"
            })).collect::<Vec<_>>(),
            "truncated": truncated, "total": 5, "through_seq": 9
        }))
        .unwrap()
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.shell.find.thread_id = "t1".to_string();
    koko.shell.find.state.begin_search("fix");
    let first = find_result_surfaces(&page(&[1, 2], true));
    // Tool hits map to the surfaces part spelling.
    assert_eq!(first.hits[0].part, "output");
    koko.shell.find.state.apply_result(first, None);
    assert_eq!(koko.shell.find.state.next_offset(), Some(2));
    // Next page appends deduped, index kept.
    assert_eq!(koko.shell.find.state.begin_next_page(), Some(2));
    assert!(koko.fold_thread_find_page_event("t1", 2, &page(&[2, 3], true)));
    let seqs: Vec<i64> = koko.shell.find.state.hits.iter().map(|h| h.seq).collect();
    assert_eq!(seqs, [1, 2, 3]);
    assert_eq!(koko.shell.find.state.index, Some(0));
    assert!(!koko.shell.find.state.loading);
    // Stale offset and other threads drop whole.
    assert!(!koko.fold_thread_find_page_event("t1", 2, &page(&[9], true)));
    assert!(!koko.fold_thread_find_page_event("t2", 4, &page(&[9], true)));
    assert_eq!(koko.shell.find.state.hits.len(), 3);
    // Failure keeps truncated+offset: load-more retries
    // the same page.
    assert_eq!(koko.shell.find.state.begin_next_page(), Some(4));
    koko.shell.find.state.fail("boom");
    assert_eq!(koko.shell.find.state.next_offset(), Some(4));
    // Last page closes the affordance.
    assert_eq!(koko.shell.find.state.begin_next_page(), Some(4));
    assert!(koko.fold_thread_find_page_event("t1", 4, &page(&[4], false)));
    assert_eq!(koko.shell.find.state.next_offset(), None);
}

#[test]
fn empty_queue_leaves_draft_and_persist_flag_untouched() {
    let mut koko = Koko::default();
    let key = koko.composer_key();
    koko.set_draft_text(&key, "keep\n".to_string(), 5);
    koko.composer.persist_dirty = false;
    koko.append_diff_comments(&[]);
    assert_eq!(koko.composer.drafts[&key].text, "keep\n");
    assert!(!koko.composer.persist_dirty);

    // No draft yet: an empty queue creates none.
    let mut fresh = Koko::default();
    let fresh_key = fresh.composer_key();
    fresh.append_diff_comments(&[]);
    assert!(!fresh.composer.drafts.contains_key(&fresh_key));
    assert!(!fresh.composer.persist_dirty);
}

#[test]
fn trailing_newline_draft_gets_exactly_one_blank_line() {
    let mut koko = Koko::default();
    let key = koko.composer_key();
    koko.set_draft_text(&key, "look at this\n".to_string(), 13);
    koko.append_diff_comments(&[comment("src/lib.rs", 42, "RIGHT", "why?")]);
    assert_eq!(
        koko.composer.drafts[&key].text,
        "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n"
    );
}

#[test]
fn empty_draft_gets_no_leading_blank_line() {
    let mut koko = Koko::default();
    let key = koko.composer_key();
    koko.append_diff_comments(&[
        comment("src/lib.rs", 42, "RIGHT", "why?"),
        comment("src/main.rs", 0, "RIGHT", "split this file"),
    ]);
    assert_eq!(
        koko.composer.drafts[&key].text,
        "src/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs\nsplit this file\n"
    );
    assert!(koko.composer.persist_dirty);
}
