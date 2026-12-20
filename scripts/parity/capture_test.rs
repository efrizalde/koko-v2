//! Headless parity capture, copied into the exact fork checkout by
//! the MVP workflow (fork Actions are disabled, so the capture rides
//! the koko-v2 windows-latest job). Renders the real app.plan at
//! 1280x820 through the shared display host and writes a binary PPM.
//!
//! Env: KOKO_CAPTURE_PLAN (plan path), KOKO_CAPTURE_OUT (ppm path),
//! KOKO_CAPTURE_DWRITE=1 for the DirectWrite/Geist label path, unset
//! or 0 for the bitmap-font preview the shipped exe used before the
//! directwrite feature was enabled. EXACT_WINDOWS_MODULE and
//! EXACT_WINDOWS_FONTS are read by the host as usual.
//!
//! Seeded scenes: with KOKO_URL/KOKO_TOKEN pointing at
//! scripts/parity/fakedaemon.py the boot settles into the seeded
//! sidebar/composer, and KOKO_CAPTURE_CLICKS="x,y;x,y" clicks after
//! the first settle (sidebar rows, composer toolbar - coordinates
//! from the local bitmap harness recipe), settling again after
//! each click. KOKO_CAPTURE_SETTLE_TICKS overrides the first
//! settle length in 50ms ticks (default 40, the boot-shell value;
//! seeded scenes pass more so daemon answers land). Without
//! KOKO_URL this is the boot/connecting shell capture as before.

#[cfg(all(windows, feature = "directwrite"))]
#[test]
fn koko_capture() {
    use exact_windows::{Display, Input, Program};
    let plan_path = std::env::var("KOKO_CAPTURE_PLAN").expect("KOKO_CAPTURE_PLAN");
    let out_path = std::env::var("KOKO_CAPTURE_OUT").expect("KOKO_CAPTURE_OUT");
    let settle_ticks: u32 = std::env::var("KOKO_CAPTURE_SETTLE_TICKS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let bytes = std::fs::read(&plan_path).expect("read plan");
    let program = Program::decode(&bytes, "/").expect("admit plan");
    let program = if std::env::var("KOKO_CAPTURE_DWRITE").as_deref() == Ok("1") {
        program.with_directwrite()
    } else {
        program
    };
    let mut display = Display::open(&program, (1280, 820), 96, || {}).expect("open display");
    display
        .dispatch(Input::Expose, |f, _| Ok(f))
        .expect("expose");
    let settle = |display: &mut Display, ticks: u32| {
        // Let the module's answers land (daemon probe, seeded
        // lists, stored state) so the frame is settled.
        for _ in 0..ticks {
            std::thread::sleep(std::time::Duration::from_millis(50));
            display.dispatch(Input::Tick, |f, _| Ok(f)).expect("tick");
        }
        display
            .dispatch(Input::Expose, |f, _| Ok(f))
            .expect("expose");
    };
    settle(&mut display, settle_ticks);
    if let Ok(clicks) = std::env::var("KOKO_CAPTURE_CLICKS") {
        for click in clicks.split(';').filter(|s| !s.is_empty()) {
            let mut parts = click.split(',');
            let x: i32 = parts
                .next()
                .and_then(|s| s.trim().parse().ok())
                .expect("click x");
            let y: i32 = parts
                .next()
                .and_then(|s| s.trim().parse().ok())
                .expect("click y");
            println!("click {x},{y}");
            display
                .dispatch(Input::Down(x, y), |f, _| Ok(f))
                .expect("down");
            display.dispatch(Input::Up(x, y), |f, _| Ok(f)).expect("up");
            // Same post-click settle as the local harness (1.2s).
            settle(&mut display, 24);
        }
    }
    let presented = display.host.presented().expect("presented frame");
    let frame = &presented.frame;
    assert_eq!((frame.width, frame.height), (1280, 820));
    let mut ppm = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
    for pixel in &frame.pixels {
        let [_, r, g, b] = pixel.to_be_bytes();
        ppm.extend_from_slice(&[r, g, b]);
    }
    std::fs::write(&out_path, ppm).expect("write ppm");
    println!("captured {out_path} ({}x{})", frame.width, frame.height);
}
