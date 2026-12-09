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

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let data_dir = arg("--data-dir");
    let root = arg("--root").unwrap_or_else(|| PathBuf::from("/tmp/koko-seed-projects"));
    let endpoint = resolve(data_dir.as_deref()).expect("resolve daemon endpoint");
    let transport = Transport::connect(&endpoint).await.expect("connect");
    let info = call(&transport, "daemon.info", json!({})).await;
    println!("daemon: {}", info["version"]);

    let provider = json!({ "kind": "claude-code", "instance": "default" });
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
            &transport,
            "projects.add",
            json!({ "path": path.to_string_lossy(), "name": name }),
        )
        .await;
        println!("project {name}: {}", p["id"]);
        project_ids.push(p["id"].as_str().unwrap_or_default().to_string());
    }

    // Fixed client-chosen thread ids (UUID v7) so driver tests and
    // parity drives can address rows deterministically.
    let tid = |n: u32| format!("01a2583e-0000-7000-8000-{n:012}");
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
        let t = call(
            &transport,
            "threads.create",
            json!({
                "project_id": project_ids[*pi],
                "provider": provider,
                "title": title,
                "thread_id": tid(i as u32 + 1),
            }),
        )
        .await;
        println!("thread {title}: {} status={}", t["id"], t["status"]);
        thread_ids.push(t["id"].as_str().unwrap_or_default().to_string());
    }

    // Free chats (no project).
    for (i, title) in [
        "Quick question about lifetimes",
        "Brainstorm names for the release",
    ]
    .iter()
    .enumerate()
    {
        let t = call(
            &transport,
            "threads.create",
            json!({ "provider": provider, "title": title, "thread_id": tid(101 + i as u32) }),
        )
        .await;
        println!("free chat {title}: {} status={}", t["id"], t["status"]);
        thread_ids.push(t["id"].as_str().unwrap_or_default().to_string());
    }

    // One thread with a first message: with no signed-in provider
    // account the turn fails, giving a Failed-state row.
    let t = call(
        &transport,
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
    thread_ids.push(t["id"].as_str().unwrap_or_default().to_string());

    // Archive the designated old thread.
    if let Some(id) = thread_ids.get(7) {
        let r = call(&transport, "threads.archive", json!({ "thread_id": id })).await;
        println!(
            "archived {id}: {}",
            if r.is_null() { "failed" } else { "ok" }
        );
    }

    // Pin one thread so pinned ordering/glyph/filter states exist.
    let r = call(
        &transport,
        "threads.update",
        json!({ "thread_id": tid(3), "pinned": true }),
    )
    .await;
    println!(
        "pinned {}: {}",
        tid(3),
        if r.is_null() { "failed" } else { "ok" }
    );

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
