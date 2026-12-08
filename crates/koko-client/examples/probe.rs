//! Daemon probe: the M1 dev harness for the protocol client.
//!
//! M1: connects to the local daemon, runs the shell sequence
//! (`daemon.info` -> lists -> global subscribe), prints the verified
//! session summary, and holds the heartbeat. The Exact shell data crate
//! runs the same sequence through the host socket.
//!
//! Usage: `cargo run -p koko-client --example probe -- [--data-dir <path>]`

use std::path::PathBuf;
use std::time::Duration;

use koko_client::connection::ConnectionEvent;
use koko_client::session::connect_shell;
use koko_core::store::{Intent, State, reduce};

fn data_dir_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data-dir" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut state = State::default();
    let material = koko_platform::preferred_material();
    println!("koko-v2 shell (M1)");
    println!("material: {material:?}");

    let _ = reduce(
        &mut state,
        Intent::Connection(ConnectionEvent::ConnectStarted),
        0.5,
    );
    let started = std::time::Instant::now();
    match connect_shell(data_dir_arg().as_deref()).await {
        Ok((transport, session)) => {
            let _ = reduce(
                &mut state,
                Intent::Connection(ConnectionEvent::SocketOpened),
                0.5,
            );
            let _ = reduce(
                &mut state,
                Intent::Connection(ConnectionEvent::AuthSucceeded),
                0.5,
            );
            println!("connection: {:?}", state.connection.state());
            println!(
                "daemon: {} (protocol {}) on {} ({}/{})",
                session.info.version,
                session.info.protocol_version,
                session.info.hostname,
                session.info.os,
                session.info.arch
            );
            println!("environment: {}", session.info.environment_id);
            println!("scopes: {}", session.info.scopes.join(", "));
            let project_count = session
                .projects
                .get("projects")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len);
            let thread_count = session
                .threads
                .get("threads")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len);
            println!("projects: {project_count}, threads: {thread_count}");
            println!(
                "subscription: {} (head_seq {})",
                session.subscription_id, session.head_seq
            );
            println!("connect sequence: {} ms", started.elapsed().as_millis());

            // Hold the session briefly, draining events, to prove liveness.
            let mut notifs = transport.notifications();
            let drain = tokio::time::timeout(Duration::from_secs(2), async {
                let mut count = 0usize;
                while notifs.recv().await.is_ok() {
                    count += 1;
                }
                count
            })
            .await;
            println!("notifications during 2s hold: {}", drain.unwrap_or(0));
        }
        Err(e) => {
            eprintln!("daemon connection failed: {e}");
            std::process::exit(1);
        }
    }
}
