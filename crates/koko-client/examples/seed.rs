//! Dev-daemon seeder for parity captures (M2+).
//!
//! Creates representative projects and threads on an isolated dev
//! daemon so populated sidebar states can be captured on both the
//! reference app and the new shell against identical data.
//!
//! Usage: `cargo run -p koko-client --example seed -- --data-dir <path> --root <dir>`
//! Project directories are created under `<root>` (plain folders;
//! `projects.add` is idempotent per path, thread creation is not —
//! run against a fresh daemon data dir for a clean seed).

use std::path::PathBuf;

use koko_client::discovery::resolve;
use koko_client::transport::Transport;
use serde_json::{Value, json};

fn arg(name: &str) -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == name {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

async fn call(t: &Transport, method: &str, params: Value) -> Value {
    match t.call(method, params).await {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{method} failed: {e:?}");
            Value::Null
        }
    }
}

/// Fixed client-chosen thread ids (UUID v7) so driver tests and
/// parity drives can address rows deterministically.
fn tid(n: u32) -> String {
    format!("01a2583e-0000-7000-8000-{n:012}")
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let data_dir = arg("--data-dir");
    let root = arg("--root").unwrap_or_else(|| PathBuf::from("/tmp/koko-seed-projects"));
    let endpoint = resolve(data_dir.as_deref()).expect("resolve daemon endpoint");
    let transport = Transport::connect(&endpoint).await.expect("connect");
    let info = call(&transport, "daemon.info", json!({})).await;
    println!("daemon: {}", info["version"]);

    let provider = json!({ "kind": "claude-code", "instance": "default" });
    let project_ids = seed_projects(&transport, &root).await;
    let thread_ids = seed_threads(&transport, &provider, &project_ids).await;
    seed_free_and_failing(&transport, &provider, &project_ids).await;
    seed_archive_and_pin(&transport, &thread_ids).await;
    if std::env::args().any(|a| a == "--transcript") {
        seed_transcript(&transport, &root, &project_ids).await;
    }
    if let Some(bulk) = arg("--bulk").and_then(|v| v.to_str().and_then(|s| s.parse::<u32>().ok())) {
        seed_bulk(&transport, &provider, &project_ids, bulk).await;
    }

    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let list = call(&transport, "threads.list", json!({})).await;
    let count = list["threads"].as_array().map_or(0, Vec::len);
    println!(
        "threads.list: {count} threads, head_seq={}",
        list["head_seq"]
    );
    if let Some(arr) = list["threads"].as_array() {
        for t in arr {
            println!("  {} | {} | {}", t["status"], t["title"], t["id"]);
        }
    }
}

async fn seed_projects(transport: &Transport, root: &std::path::Path) -> Vec<String> {
    let projects = [
        ("alpha", "Alpha Service"),
        ("beta", "Beta Mobile"),
        ("gamma", "Gamma Experiments With A Long Project Name"),
    ];
    let mut project_ids = Vec::new();
    for (dir, name) in projects {
        let path = root.join(dir);
        std::fs::create_dir_all(&path).expect("create project dir");
        let p = call(
            transport,
            "projects.add",
            json!({ "path": path.to_string_lossy(), "name": name }),
        )
        .await;
        println!("project {name}: {}", p["id"]);
        project_ids.push(p["id"].as_str().unwrap_or_default().to_string());
    }
    project_ids
}

async fn seed_threads(
    transport: &Transport,
    provider: &Value,
    project_ids: &[String],
) -> Vec<String> {
    let threads: [(usize, &str); 8] = [
        (0, "Fix the flaky checkout test"),
        (
            0,
            "Add retry backoff to the payment webhook handler and cover it with tests",
        ),
        (0, "Investigate p99 latency"),
        (1, "Crash on rotation in the photo picker"),
        (1, "Offline queue for uploads"),
        (2, "Prototype the new onboarding flow"),
        (2, "Spike: on-device summarization"),
        (0, "Old thread to archive"),
    ];
    let mut thread_ids = Vec::new();
    for (i, (pi, title)) in threads.iter().enumerate() {
        let n = u32::try_from(i).expect("seed index") + 1;
        let t = call(
            transport,
            "threads.create",
            json!({
                "project_id": project_ids[*pi],
                "provider": provider,
                "title": title,
                "thread_id": tid(n),
            }),
        )
        .await;
        println!("thread {title}: {} status={}", t["id"], t["status"]);
        thread_ids.push(t["id"].as_str().unwrap_or_default().to_string());
    }
    thread_ids
}

/// Free chats plus one thread whose first message fails without a
/// signed-in provider account (Failed-state row).
async fn seed_free_and_failing(transport: &Transport, provider: &Value, project_ids: &[String]) {
    for (i, title) in [
        "Quick question about lifetimes",
        "Brainstorm names for the release",
    ]
    .iter()
    .enumerate()
    {
        let n = 101 + u32::try_from(i).expect("seed index");
        let t = call(
            transport,
            "threads.create",
            json!({ "provider": provider, "title": title, "thread_id": tid(n) }),
        )
        .await;
        println!("free chat {title}: {} status={}", t["id"], t["status"]);
    }

    let t = call(
        transport,
        "threads.create",
        json!({
            "project_id": project_ids[1],
            "provider": provider,
            "title": "Turn that will fail without an account",
            "thread_id": tid(201),
            "message": { "parts": [{ "type": "text", "text": "Say hello." }] },
        }),
    )
    .await;
    println!("failing thread: {} status={}", t["id"], t["status"]);
}

async fn seed_archive_and_pin(transport: &Transport, thread_ids: &[String]) {
    if let Some(id) = thread_ids.get(7) {
        let r = call(transport, "threads.archive", json!({ "thread_id": id })).await;
        println!(
            "archived {id}: {}",
            if r.is_null() { "failed" } else { "ok" }
        );
    }

    // Pin one thread so pinned ordering/glyph/filter states exist.
    let r = call(
        transport,
        "threads.update",
        json!({ "thread_id": tid(3), "pinned": true }),
    )
    .await;
    println!(
        "pinned {}: {}",
        tid(3),
        if r.is_null() { "failed" } else { "ok" }
    );
}

/// Bulk threads for list-performance checks (`--bulk N`): N extra
/// threads spread across the seeded projects, fixed ids from 1000.
async fn seed_bulk(transport: &Transport, provider: &Value, project_ids: &[String], count: u32) {
    for i in 0..count {
        let n = 1000 + i;
        let pi = usize::try_from(i).expect("bulk index") % project_ids.len();
        call(
            transport,
            "threads.create",
            json!({
                "project_id": project_ids[pi],
                "provider": provider,
                "title": format!("Bulk thread {i} for list performance"),
                "thread_id": format!("01a2583e-0000-7000-8000-{n:012}"),
            }),
        )
        .await;
    }
    println!("bulk: {count} threads");
}

/// M3 transcript seed: registers the daemon's ACP replay agent as an
/// `acp/echo` account and runs two scripted turns (thinking, tool
/// calls with a diff, Markdown answer with code + image) through
/// the real pipeline. Fixture files land under `<root>/acp/`.
async fn seed_transcript(transport: &Transport, root: &std::path::Path, project_ids: &[String]) {
    let acp_dir = root.join("acp");
    std::fs::create_dir_all(&acp_dir).expect("acp dir");
    let fixtures_src = std::env::var("KOKO_ACP_FIXTURES").unwrap_or_else(|_| {
        "/home/hatch/workspace/koko-work/koko/crates/koko-daemon/src/orchestrator/acp_fixtures"
            .to_string()
    });
    let replay = acp_dir.join("replay.py");
    std::fs::copy(format!("{fixtures_src}/replay.py"), &replay).expect("copy replay.py");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&replay, std::fs::Permissions::from_mode(0o755))
            .expect("chmod replay");
    }
    let fixture = acp_dir.join("transcript.json");
    std::fs::write(&fixture, TRANSCRIPT_FIXTURE).expect("write fixture");

    // A small PNG the answer references as a thread file.
    let alpha = root.join("alpha");
    std::fs::write(alpha.join("diagram.png"), TINY_PNG).expect("write png");
    std::fs::write(alpha.join("README.md"), "# Alpha Service\n\nBefore.\n").expect("readme");
    // Git repo so turn diffs/checkpoints have something to read.
    let _ = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&alpha)
        .status();
    let _ = std::process::Command::new("git")
        .args(["add", "-A"])
        .current_dir(&alpha)
        .status();
    let _ = std::process::Command::new("git")
        .args([
            "-c",
            "user.email=seed@koko.dev",
            "-c",
            "user.name=Seed",
            "commit",
            "-qm",
            "seed",
        ])
        .current_dir(&alpha)
        .status();

    // Register the echo account.
    let settings = call(transport, "settings.get", json!({})).await;
    let mut updated = settings.clone();
    updated["providers"]["acp"]["accounts"]["echo"] = json!({
        "name": "Echo",
        "directory": acp_dir.to_string_lossy(),
        "acp": {
            "source": "local",
            "program": replay.to_string_lossy(),
            "args": ["--fixture", fixture.to_string_lossy()],
        },
    });
    let result = call(
        transport,
        "settings.update",
        json!({ "settings": updated, "base": settings }),
    )
    .await;
    if result.is_null() {
        eprintln!("settings.update failed; transcript seed aborted");
        return;
    }

    let thread_id = tid(301);
    let created = call(
        transport,
        "threads.create",
        json!({
            "pin_account": true,
            "project_id": project_ids[0],
            "provider": { "kind": "acp", "instance": "echo" },
            "title": "Rich transcript fixture",
            "thread_id": thread_id,
        }),
    )
    .await;
    println!("transcript thread: {}", created["id"]);

    for prompt in [
        "Fix the flaky checkout test and summarize.",
        "Now write the release notes.",
    ] {
        call(
            transport,
            "threads.send",
            json!({
                "thread_id": thread_id,
                "message": { "parts": [{ "type": "text", "text": prompt }] },
            }),
        )
        .await;
        wait_turn_settled(transport, &thread_id).await;
    }
    let snap = call(
        transport,
        "threads.get",
        json!({ "thread_id": thread_id }),
    )
    .await;
    let entries = snap["transcript"].as_array().map_or(0, Vec::len);
    println!("transcript entries: {entries}");
}

/// Polls `threads.get`, approving permission asks, until the
/// latest turn settles (or ~30s pass).
async fn wait_turn_settled(transport: &Transport, thread_id: &str) {
    for _ in 0..60 {
        let snap = call(
            transport,
            "threads.get",
            json!({ "thread_id": thread_id }),
        )
        .await;
        if let Some(approvals) = snap["pending_approvals"].as_array() {
            for approval in approvals {
                call(
                    transport,
                    "approvals.respond",
                    json!({
                        "approval_id": approval["id"],
                        "decision": "allow_once",
                    }),
                )
                .await;
            }
        }
        let status = snap["thread"]["status"].as_str().unwrap_or_default();
        if status != "running" && status != "awaiting-approval" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    eprintln!("turn did not settle in time");
}

/// 1×1 transparent PNG.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const TRANSCRIPT_FIXTURE: &str = r##"{
  "agent": "koko-v2 M3 transcript fixture: thinking, read + command + search + edit tools, then a Markdown answer with code, a diff fence and an image; second turn is a short answer.",
  "initialize": {
    "protocolVersion": 1,
    "agentInfo": { "name": "echo-acp", "title": "Echo", "version": "0.1.0" },
    "agentCapabilities": { "loadSession": false, "promptCapabilities": { "image": false }, "mcpCapabilities": { "http": true } },
    "authMethods": [{ "id": "echo-key", "name": "Echo API key", "type": "env_var", "vars": [{ "name": "ECHO_API_KEY", "label": "Echo key" }] }]
  },
  "session/new": {
    "sessionId": "echo-session-1",
    "modes": { "currentModeId": "default", "availableModes": [{ "id": "default", "name": "Ask" }, { "id": "yolo", "name": "Allow everything" }] },
    "configOptions": [
      { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "echo-small",
        "options": [{ "value": "echo-small", "name": "Echo small" }, { "value": "echo-large", "name": "Echo large" }] }
    ]
  },
  "session/prompt": [
    [
      { "update": { "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "The checkout test flakes on retry timing. Let me read the test, run it, and check the backoff code." } } },
      { "update": { "sessionUpdate": "tool_call", "toolCallId": "read-1", "title": "Read tests/checkout.rs", "kind": "read", "status": "pending", "locations": [{ "path": "tests/checkout.rs" }] } },
      { "update": { "sessionUpdate": "tool_call_update", "toolCallId": "read-1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "#[test]\nfn checkout_retries() {\n    let clock = FakeClock::new();\n    assert!(checkout(&clock).is_ok());\n}" } }] } },
      { "update": { "sessionUpdate": "tool_call", "toolCallId": "bash-1", "title": "cargo test checkout", "kind": "execute", "status": "pending" } },
      { "update": { "sessionUpdate": "tool_call_update", "toolCallId": "bash-1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "running 1 test\ntest checkout_retries ... FAILED\nassertion failed: checkout(&clock).is_ok()\ntest result: FAILED. 0 passed; 1 failed" } }] } },
      { "update": { "sessionUpdate": "tool_call", "toolCallId": "grep-1", "title": "Search backoff in src", "kind": "search", "status": "pending" } },
      { "update": { "sessionUpdate": "tool_call_update", "toolCallId": "grep-1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "src/retry.rs:14: let delay = Duration::from_millis(50 * attempt);" } }] } },
      { "update": { "sessionUpdate": "agent_message_chunk", "messageId": "a1", "content": { "type": "text", "text": "Found it — the backoff uses wall-clock sleeps the fake clock never advances. Fixing the retry to take the clock:" } } },
      { "update": { "sessionUpdate": "tool_call", "toolCallId": "edit-1", "title": "Edit src/retry.rs", "kind": "edit", "status": "pending", "locations": [{ "path": "src/retry.rs" }] } },
      { "ask": { "method": "session/request_permission", "params": { "sessionId": "$SESSION",
        "toolCall": { "toolCallId": "edit-1", "title": "Edit src/retry.rs", "kind": "edit", "locations": [{ "path": "src/retry.rs" }] },
        "options": [{ "optionId": "edit-once", "name": "Allow", "kind": "allow_once" }, { "optionId": "edit-always", "name": "Always", "kind": "allow_always" }, { "optionId": "edit-no", "name": "Reject", "kind": "reject_once" }] } } },
      { "update": { "sessionUpdate": "tool_call_update", "toolCallId": "edit-1", "status": "completed",
        "content": [{ "type": "diff", "path": "src/retry.rs", "oldText": "let delay = Duration::from_millis(50 * attempt);\nstd::thread::sleep(delay);\n", "newText": "let delay = Duration::from_millis(50 * attempt);\nclock.sleep(delay);\n" }] } },
      { "update": { "sessionUpdate": "agent_message_chunk", "messageId": "a2", "content": { "type": "text", "text": "## Fixed\n\nThe retry loop now sleeps on the injected `Clock`, so the fake clock in the test controls it. **No wall-clock waits remain** in `src/retry.rs`.\n\n- Backoff: 50ms × attempt, capped at 2s\n- Test: `checkout_retries` passes 50/50 runs\n- Docs: [retry design](https://example.com/retry)\n\n```rust\npub fn retry(clock: &dyn Clock, attempt: u32) {\n    let delay = Duration::from_millis(50 * attempt);\n    clock.sleep(delay);\n}\n```\n\nThe change in one view:\n\n```diff\n@@ -12,3 +12,3 @@\n let delay = Duration::from_millis(50 * attempt);\n-std::thread::sleep(delay);\n+clock.sleep(delay);\n```\n\n![retry diagram](diagram.png)\n\n> The flake was never in the assertion — the test was racing real time." } } },
      { "reply": { "stopReason": "end_turn", "usage": { "totalTokens": 420, "inputTokens": 380, "outputTokens": 40, "cachedReadTokens": 300 } } }
    ],
    [
      { "update": { "sessionUpdate": "agent_message_chunk", "messageId": "b1", "content": { "type": "text", "text": "Release notes draft:\n\n1. Checkout retry no longer flakes under fake clocks.\n2. Backoff is capped at 2s.\n\nShip it when CI is green." } } },
      { "reply": { "stopReason": "end_turn", "usage": { "totalTokens": 90, "inputTokens": 70, "outputTokens": 20 } } }
    ]
  ]
}"##;
