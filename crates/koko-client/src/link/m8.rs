use super::{LinkEvent, LinkOutput};
use serde::Deserialize;
use serde_json::Value;

/// Org overlay from one thread payload; malformed org fields
/// fall back to unorganized (the summary row is never lost).
pub(super) fn decode_org(value: &Value) -> koko_protocol::projects::ThreadOrg {
    let mut org: koko_protocol::projects::ThreadOrg =
        koko_protocol::projects::ThreadOrg::deserialize(value).unwrap_or_default();
    if org.id.trim().is_empty()
        && let Some(id) = value.get("id").and_then(Value::as_str)
    {
        org.id = id.to_string();
    }
    // Padding is not identity: the org joins its summary by
    // id, so a padded join key (or lineage id) would never
    // match the canonical thread id downstream. Blank
    // lineage ids name nothing and read as absent.
    org.id = org.id.trim().to_string();
    for lineage in [&mut org.archived_with, &mut org.comparison_group_id] {
        *lineage = lineage
            .take()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
    }
    org
}

/// Org overlays beside a `threads.list` result's summaries.
pub(super) fn decode_org_list(result: &Value) -> Vec<koko_protocol::projects::ThreadOrg> {
    result
        .get("threads")
        .and_then(Value::as_array)
        .map_or_default(|rows| rows.iter().map(decode_org).collect())
}

/// Decodes one typed M8 answer into its event. Unknown/mutation
/// methods answer `M8CallDone` so the driver re-lists.
pub(super) fn on_m8_response(
    method: &str,
    thread_id: Option<String>,
    offset: Option<u32>,
    result: Value,
    out: &mut LinkOutput,
) {
    use koko_protocol::projects as m8;
    // Undecodable payloads surface as M8CallFailed, never silent
    // empty pages: protocol drift must be visible on its surface.
    macro_rules! decode {
        ($t:ty) => {
            match serde_json::from_value::<$t>(result) {
                Ok(value) => value,
                Err(err) => {
                    out.events.push(LinkEvent::M8CallFailed {
                        method: method.to_string(),
                        message: format!("{method} response did not decode: {err}"),
                    });
                    return;
                }
            }
        };
    }
    match method {
        m8::methods::PROJECTS_LIST => {
            let list = decode!(m8::ProjectsListDetailResult);
            out.events.push(LinkEvent::ProjectDetails(list.projects));
        }
        m8::methods::SCHEDULES_LIST => {
            let list = decode!(m8::SchedulesListResult);
            out.events.push(LinkEvent::Schedules(Box::new(list)));
        }
        m8::methods::NOTES_LIST => {
            let list = decode!(m8::NotesListResult);
            out.events.push(LinkEvent::Notes(Box::new(list)));
        }
        m8::methods::TASKS_ITEMS_LIST => {
            let list = decode!(m8::TaskItemsListResult);
            out.events.push(LinkEvent::Tasks(Box::new(list)));
        }
        m8::methods::THREADS_SEARCH => {
            let page = decode!(m8::HistorySearchResult);
            out.events.push(LinkEvent::HistorySearch(Box::new(page)));
        }
        m8::methods::THREADS_FIND => {
            let page = decode!(m8::ThreadsFindResult);
            let thread_id = thread_id.unwrap_or_default();
            // Offset pages append; first pages replace. The
            // offset rides the event so core can drop a page
            // that does not continue the current search.
            match offset {
                Some(offset) if offset > 0 => out.events.push(LinkEvent::ThreadFindPage {
                    thread_id,
                    offset,
                    result: Box::new(page),
                }),
                _ => out.events.push(LinkEvent::ThreadFind {
                    thread_id,
                    result: Box::new(page),
                }),
            }
        }
        m8::methods::GIT_LOG => {
            let page = decode!(m8::GitLogResult);
            let thread_id = thread_id.unwrap_or_default();
            match offset {
                Some(offset) if offset > 0 => out.events.push(LinkEvent::GitLogPage {
                    thread_id,
                    offset,
                    result: Box::new(page),
                }),
                _ => out.events.push(LinkEvent::GitLog {
                    thread_id,
                    result: Box::new(page),
                }),
            }
        }
        m8::methods::SCHEDULES_PREVIEW => {
            let preview = decode!(m8::SchedulesPreviewResult);
            out.events
                .push(LinkEvent::SchedulePreview(Box::new(preview)));
        }
        m8::methods::PROJECTS_ROOTS_PREVIEW => {
            let preview = decode!(m8::ProjectsRootsPreviewResult);
            out.events.push(LinkEvent::RootsPreview(Box::new(preview)));
        }
        m8::methods::NOTES_GET => {
            let note = decode!(m8::NotesGetResult);
            out.events.push(LinkEvent::NoteDetail(Box::new(note)));
        }
        _ => on_m8_detail_response(method, result, out),
    }
}

/// Detail/search M8 answers (split from `on_m8_response`):
/// schedules/tasks get, notes search/tidy, project roots/
/// browse/scan/members/map, and thread org answers. Mutations
/// and unknown methods answer `M8CallDone` so the driver
/// re-lists.
pub(super) fn on_m8_detail_response(method: &str, result: Value, out: &mut LinkOutput) {
    use koko_protocol::projects as m8;
    macro_rules! decode {
        ($t:ty) => {
            match serde_json::from_value::<$t>(result) {
                Ok(value) => value,
                Err(err) => {
                    out.events.push(LinkEvent::M8CallFailed {
                        method: method.to_string(),
                        message: format!("{method} response did not decode: {err}"),
                    });
                    return;
                }
            }
        };
    }
    match method {
        m8::methods::THREADS_UPDATE => {
            // Org actions answer the full thread; fold summary +
            // org now instead of waiting on `thread_updated`.
            let org = decode_org(&result);
            let thread = decode!(koko_protocol::model::ThreadSummary);
            out.events.push(LinkEvent::ThreadUpdated {
                thread: Box::new(thread),
                org: Box::new(org),
            });
        }
        m8::methods::THREADS_FORK => {
            let org = decode_org(&result);
            let thread = decode!(koko_protocol::model::ThreadSummary);
            out.events.push(LinkEvent::ThreadCreated {
                thread: Box::new(thread),
                org: Box::new(org),
            });
        }
        m8::methods::SCHEDULES_GET => {
            let detail = decode!(m8::ScheduleDetail);
            out.events.push(LinkEvent::ScheduleDetail(Box::new(detail)));
        }
        m8::methods::TASKS_ITEMS_GET => {
            let detail = decode!(m8::TaskItemsGetResult);
            out.events.push(LinkEvent::TaskDetail(Box::new(detail)));
        }
        m8::methods::NOTES_SEARCH => {
            let hits = decode!(m8::NotesSearchResult);
            out.events.push(LinkEvent::NotesSearch(Box::new(hits)));
        }
        m8::methods::NOTES_TIDY_OFFER | m8::methods::NOTES_TIDY_SNOOZE => {
            let offer = decode!(m8::TidyOffer);
            out.events.push(LinkEvent::NotesTidyOffer(Box::new(offer)));
        }
        m8::methods::PROJECTS_BROWSE => {
            let browse = decode!(m8::ProjectsBrowseResult);
            out.events.push(LinkEvent::ProjectsBrowse(Box::new(browse)));
        }
        m8::methods::PROJECTS_SCAN_REPOS => {
            let scan = decode!(m8::ProjectsScanReposResult);
            out.events.push(LinkEvent::ScanRepos(Box::new(scan)));
        }
        m8::methods::PROJECTS_MEMBERS_STATUS => {
            let status = decode!(m8::ProjectsMembersStatusResult);
            out.events.push(LinkEvent::MembersStatus(Box::new(status)));
        }
        m8::methods::PROJECTS_MAP => {
            let map = decode!(m8::ProjectsMapResult);
            out.events.push(LinkEvent::ProjectMap(Box::new(map)));
        }
        m8::methods::PROJECTS_ADD => {
            let project = decode!(m8::ProjectDetail);
            out.events.push(LinkEvent::ProjectAdded(Box::new(project)));
        }
        _ => out.events.push(LinkEvent::M8CallDone {
            method: method.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::decode_org;
    use serde_json::json;

    #[test]
    fn decode_org_canonicalizes_join_and_lineage_ids() {
        // Padding is not identity: a padded join key would
        // never match the canonical thread id downstream,
        // and blank lineage ids read as absent.
        let org = decode_org(&json!({
            "id": " t1 ",
            "archived_with": " parent ",
            "comparison_group_id": "  ",
            "tags": ["urgent"],
        }));
        assert_eq!(org.id, "t1");
        assert_eq!(org.archived_with, Some("parent".to_string()));
        assert_eq!(org.comparison_group_id, None);
        assert_eq!(org.tags, ["urgent"]);
        // A blank org id falls back to the payload id,
        // canonicalized the same way.
        let org = decode_org(&json!({ "id": " t2 ", "older_at": "  " }));
        assert_eq!(org.id, "t2");
        assert_eq!(decode_org(&json!({})).id, "");
        assert_eq!(decode_org(&json!({"id": "  "})).id, "");
    }
}
