//! Koko v2 shell entry point (composition root).
//!
//! M1: wires the store, client, and platform material selection, and
//! proves the daemon link. The declarative UI surface attaches here once
//! the framework pin is integrated.

use koko_client::connection::ConnectionEvent;
use koko_core::store::{Intent, State, reduce};

fn main() {
    let mut state = State::default();
    let material = koko_platform::preferred_material();
    let effects = reduce(
        &mut state,
        Intent::Connection(ConnectionEvent::ConnectStarted),
        0.5,
    );
    println!("koko-v2 shell (M1 scaffold)");
    println!("material: {material:?}");
    println!("connection: {:?}", state.connection.state());
    println!("effects: {effects:?}");
    println!(
        "light bg: {:?}",
        koko_ui::tokens::placeholder::LIGHT.palette.background
    );
}
