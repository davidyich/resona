//! Local Resona CLI and in-process searchable library index.
mod search;
pub use search::{LibraryIndex, SearchHit};
mod client;
mod protocol;
mod server;
pub use client::{Outcome, default_profile_root, run, run_in};
pub use server::CliServer;

#[derive(serde::Serialize)]
struct Endpoint {
    path: String,
    token: String,
}

fn endpoint_path(id: &str) -> String {
    if cfg!(windows) {
        format!(r"\\.\pipe\resona-{id}")
    } else {
        format!("/tmp/resona-{id}.sock")
    }
}
fn valid_endpoint(path: &str) -> bool {
    let Some((_, tail)) = path.split_once("resona-") else {
        return false;
    };
    let id = tail.strip_suffix(".sock").unwrap_or(tail);
    id.len() == 24
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        && path == endpoint_path(id)
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
}
