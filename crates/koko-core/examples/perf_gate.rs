//! Perf gate harness (M9/M11, ADR 0001): CPU cost of the
//! transcript fold and turn grouping at 1,000-message scale.
//!
//! This measures the work the app controls per frame — folding a
//! snapshot into blocks, grouping blocks into turns, and deriving
//! a virtualized scroll window — not painting. Painted scroll
//! frame rate and windowed idle CPU still need a real host; see
//! `docs/release-perf-gate.md` for that procedure.
//!
//! Run: `cargo run --release -p koko-core --example perf_gate`
//! Exit code is non-zero when a median exceeds its budget, so CI
//! can gate on it. Budgets are provisional until the first CI
//! numbers land (M11 calibration); they are set at half a 60 Hz
//! frame for per-frame work so painting keeps the other half.

use std::hint::black_box;
use std::time::{Duration, Instant};

use koko_core::transcript::{
    Block, RowContext, TranscriptState, build_rows, entry_to_block, group_turns,
};
use koko_protocol::transcript::{
    ContentPart, EventOrigin, StopReason, TranscriptEntry, Usage, UserMessage,
};

/// Turns in the fixture; two messages per turn (user + assistant)
/// plus a settlement block, matching `docs/perf-m3.md`.
const TURNS: i64 = 500;
/// Repetitions per measurement; the median is reported.
const REPS: usize = 51;
/// Per-frame budget: half of a 60 Hz frame.
const FRAME_BUDGET: Duration = Duration::from_micros(8_333);
/// One-shot snapshot fold budget (thread open, not per frame).
const FOLD_BUDGET: Duration = Duration::from_millis(50);

fn markdown(turn: i64) -> String {
    // Every 10th turn carries a Rust fence, every 5th a list,
    // mirroring the perf-m3 fixture shape.
    if turn % 10 == 0 {
        format!("Answer {turn}.\n\n```rust\nfn turn_{turn}() {{}}\n```\n")
    } else if turn % 5 == 0 {
        format!("Answer {turn}.\n\n- one\n- two\n- three\n")
    } else {
        format!("Answer {turn}: a short Markdown paragraph with **bold** and `code`.")
    }
}

fn entries() -> Vec<TranscriptEntry> {
    let mut out = Vec::with_capacity(usize::try_from(TURNS * 3).unwrap_or(0));
    for turn in 0..TURNS {
        let turn_id = format!("turn-{turn}");
        let seq = turn * 3;
        out.push(TranscriptEntry::User {
            id: format!("user-{turn}"),
            turn_id: turn_id.clone(),
            seq,
            message: UserMessage {
                parts: vec![ContentPart::Text {
                    text: format!("Question {turn}?"),
                }],
            },
            at: "2026-12-19T00:00:00Z".to_string(),
        });
        out.push(TranscriptEntry::Assistant {
            id: format!("assistant-{turn}"),
            turn_id: turn_id.clone(),
            seq: seq + 1,
            origin: EventOrigin::Root,
            segment: 0,
            text: markdown(turn),
            thinking: None,
            thinking_complete: true,
            complete: true,
            at: "2026-12-19T00:00:01Z".to_string(),
        });
        out.push(TranscriptEntry::TurnSummary {
            turn_id,
            seq: seq + 2,
            stop_reason: StopReason::Completed,
            usage: Usage::default(),
            cost_usd: None,
            duration_ms: 1_000,
            terminal_message_id: Some(format!("assistant-{turn}")),
            error: None,
            problem: None,
            at: "2026-12-19T00:00:02Z".to_string(),
        });
    }
    out
}

fn blocks() -> Vec<Block> {
    entries().iter().filter_map(entry_to_block).collect()
}

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

fn measure(name: &str, budget: Duration, mut run: impl FnMut()) -> bool {
    // One warm-up so allocator/page faults land outside samples.
    run();
    let samples: Vec<Duration> = (0..REPS)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .collect();
    let med = median(samples);
    let pass = med <= budget;
    println!(
        "{name}: median {:.3} ms, budget {:.3} ms, {}",
        med.as_secs_f64() * 1_000.0,
        budget.as_secs_f64() * 1_000.0,
        if pass { "PASS" } else { "FAIL" }
    );
    pass
}

fn main() {
    let fixture = entries();
    let folded = blocks();
    println!(
        "fixture: {} entries, {} blocks ({} turns, 1000 messages)",
        fixture.len(),
        folded.len(),
        TURNS
    );
    assert_eq!(folded.len(), fixture.len(), "every entry folds to a block");

    let mut ok = true;

    // Thread open: fold a 1,000-message snapshot into blocks.
    ok &= measure("snapshot fold (1000 messages)", FOLD_BUDGET, || {
        let out: Vec<Block> = fixture.iter().filter_map(entry_to_block).collect();
        black_box(out.len());
    });

    // Full grouping: the worst case if grouping ever runs over the
    // whole loaded transcript in one frame.
    ok &= measure("group_turns (all blocks)", FRAME_BUDGET, || {
        black_box(group_turns(black_box(&folded)).len());
    });

    // Scroll step: derive one virtualized window (80 blocks,
    // roughly two viewports of rows) at successive offsets, the
    // per-frame work while scrolling the 1,000-message transcript.
    let window = 80_usize;
    let mut offset = 0_usize;
    ok &= measure("scroll window derive (80 blocks)", FRAME_BUDGET, || {
        let end = (offset + window).min(folded.len());
        black_box(group_turns(black_box(&folded[offset..end])).len());
        offset += 40;
        if offset + window > folded.len() {
            offset = 0;
        }
    });

    // Live announce path: the data crate rebuilds every row from
    // all blocks on each transcript announce (lib.rs
    // transcript_value), so this, not the window derive, is the
    // per-frame cost the app actually pays while streaming.
    let mut live_state = TranscriptState::new("perf");
    live_state.blocks.clone_from(&folded);
    let ctx = RowContext::default();
    ok &= measure(
        "build_rows (all blocks, live announce)",
        FRAME_BUDGET,
        || {
            black_box(build_rows(black_box(&live_state), black_box(&ctx)).len());
        },
    );

    // Paging: prepend an older 40-turn page into a loaded state
    // (the perf-m3 page size), merge + sort included.
    let page = koko_protocol::transcript::ThreadsGetResult {
        thread: serde_json::json!({ "last_seq": TURNS * 3 }),
        transcript: fixture[..120].to_vec(),
        next_before_seq: None,
        as_of_seq: Some(TURNS * 3),
        pending_approvals: Vec::new(),
        pending_questions: Vec::new(),
        provider_commands: Vec::new(),
        provider_usage: None,
        notes: serde_json::Value::Null,
        runtime_tasks: Vec::new(),
    };
    ok &= measure("prepend 40-turn page", FRAME_BUDGET, || {
        let mut state = TranscriptState::new("perf");
        state.blocks.clone_from(&folded);
        state.prepend_page(black_box(&page));
        black_box(state.blocks.len());
    });

    if ok {
        println!("perf gate: PASS");
    } else {
        println!("perf gate: FAIL");
        std::process::exit(1);
    }
}
