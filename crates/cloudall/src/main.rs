//! `cloudall` — scriptable CLI client for `cloudalld` over local IPC.
//!
//! Scaffold entry point. The planned command surface, JSON output, exit
//! codes, and hooks are documented in `docs/TECHNICAL_DESIGN.md` §9.

fn main() {
    println!(
        "cloudall {} (scaffold) — see docs/TECHNICAL_DESIGN.md §9 for the planned CLI",
        env!("CARGO_PKG_VERSION")
    );
}
