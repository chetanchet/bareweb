pub mod json;
pub mod protocol;
pub mod session;

pub use json::{parse_json, stringify, stringify_pretty, JsonError, JsonValue};
pub use protocol::{
    handle_request, is_loopback_addr, is_quit_request, run_http_server,
    run_http_server_with_options, run_stdio_loop, MAX_HTTP_BODY_BYTES,
};
pub use session::{
    read_rss_kb, AgentError, BrowserSession, HistoryEntry, SessionConfig, SessionStats,
};
pub use bareweb_net::RuntimeProfile;

#[cfg(test)]
mod tests;
