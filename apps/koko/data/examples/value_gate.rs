//! Perf: shape -> Value conversion for transcript rows (M11).
//! The data crate converts every row via ContractValue::to_value
//! on each announce; this times that conversion alone at
//! 1,500-row scale (perf-m3 fixture), median of 51.
//! Run: cargo run --release -p koko-data --example value_gate
use koko_data::shapes::{ContractValue, TranscriptRow};
use std::hint::black_box;
use std::time::{Duration, Instant};

fn rows() -> Vec<TranscriptRow> {
    (0..1500)
        .map(|i| TranscriptRow {
            kind: if i % 3 == 0 {
                "user".into()
            } else {
                "prose".into()
            },
            key: format!("row-{i}"),
            text: format!("Answer {i}: a short Markdown paragraph with **bold** and `code`."),
            detail: String::new(),
            meta: "12:00".into(),
            toggle: String::new(),
            expanded: false,
            live: false,
            error: false,
            icon: String::new(),
            extra: String::new(),
            tone: "normal".into(),
            indent: false,
            action_id: String::new(),
            action_params: String::new(),
            secondary_id: String::new(),
            detail_text: String::new(),
            hover_only: false,
            can_copy: true,
            can_save: false,
            clamped: false,
            depth: 0.0,
            find_segs: Vec::new(),
            cells: Vec::new(),
            height: 0.0,
        })
        .collect()
}
fn main() {
    let rows = rows();
    let mut times: Vec<Duration> = (0..52)
        .map(|_| {
            let t = Instant::now();
            let v: Vec<_> = rows.iter().map(|r| r.to_value()).collect();
            black_box(&v);
            t.elapsed()
        })
        .collect();
    times.remove(0);
    times.sort();
    let median = times[times.len() / 2];
    println!(
        "to_value x1500 rows: median {:.3} ms ({:.2} us/row)",
        median.as_secs_f64() * 1e3,
        median.as_secs_f64() * 1e6 / 1500.0
    );
    if median > Duration::from_micros(8333) {
        std::process::exit(1);
    }
}
