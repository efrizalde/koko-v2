//! Headless parity capture, copied into the exact fork checkout by
//! the MVP workflow (fork Actions are disabled, so the capture rides
//! the koko-v2 windows-latest job). Renders the real app.plan at
//! 1280x820 through the shared display host and writes a binary PPM.
//!
//! Env: KOKO_CAPTURE_PLAN (plan path), KOKO_CAPTURE_OUT (ppm path),
//! KOKO_CAPTURE_DWRITE=1 for the DirectWrite/Geist label path, unset
//! or 0 for the bitmap-font preview the shipped exe used before the
//! directwrite feature was enabled. EXACT_WINDOWS_MODULE and
//! EXACT_WINDOWS_FONTS are read by the host as usual. No daemon is
//! expected: the capture is the boot/connecting shell, compared
//! against the shell references, not a seeded surface.

#[cfg(all(windows, feature = "directwrite"))]
#[test]
fn koko_capture() {
    use exact_windows::{Display, Input, Program};
    let plan_path = std::env::var("KOKO_CAPTURE_PLAN").expect("KOKO_CAPTURE_PLAN");
    let out_path = std::env::var("KOKO_CAPTURE_OUT").expect("KOKO_CAPTURE_OUT");
    let bytes = std::fs::read(&plan_path).expect("read plan");
    let program = Program::decode(&bytes, "/").expect("admit plan");
    let program = if std::env::var("KOKO_CAPTURE_DWRITE").as_deref() == Ok("1") {
        program.with_directwrite()
    } else {
        program
    };
    let mut display = Display::open(&program, (1280, 820), 96, || {}).expect("open display");
    display.dispatch(Input::Expose, |f, _| Ok(f)).expect("expose");
    // Let the module's first answers land (daemon probe, stored
    // state) so the frame is the settled boot shell.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        display.dispatch(Input::Tick, |f, _| Ok(f)).expect("tick");
    }
    display.dispatch(Input::Expose, |f, _| Ok(f)).expect("expose");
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
