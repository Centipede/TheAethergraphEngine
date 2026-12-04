mod app_settings;
mod hocr_parser;
mod image_utils;
mod mcp;
mod ocr;
mod ocr_client;
mod ocr_local;
mod ocr_poll;
mod pdf;
mod routes;
mod secrets;
mod state;

use state::AppState;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    let state = AppState::from_env();
    let app = routes::build_router(state);

    // Overridable so a second instance can be run against a throwaway
    // PROJECTS_DIR without fighting the main one for the port — binding a busy
    // port otherwise fails quietly enough that requests meant for the test
    // server reach the real one and write to real books.
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let listener = match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("could not listen on 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };
    println!("Listening on http://127.0.0.1:{port}");
    axum::serve(listener, app).await.unwrap();
}
