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
