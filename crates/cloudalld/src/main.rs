//! `cloudalld` — CloudAll sync daemon exposing a local HTTP REST API.

use cloudalld::{run_until_shutdown, Paths};

#[tokio::main]
async fn main() {
    let paths = Paths::from_env();
    let addr = std::env::var("CLOUDALL_API_ADDR").ok();
    if let Err(error) = run_until_shutdown(paths, addr).await {
        eprintln!("cloudalld: {error}");
        std::process::exit(1);
    }
}
