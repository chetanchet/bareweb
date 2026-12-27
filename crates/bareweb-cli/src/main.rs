//! `bareweb` — minimal, zero-Google, privacy-first browser CLI & AI-agent engine.

mod args;
mod interactive;
mod render;
mod term;

use std::env;
use std::process;

use args::{parse_args, usage_text, Mode, Options};
use bareweb_agent::{
    run_http_server, run_mcp_stdio_loop, run_stdio_loop, BrowserSession, SessionConfig,
};
use interactive::run_interactive;
use render::{format_dump, format_stats, save_screenshot_with_chrome};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn build_session(opts: &Options) -> Result<BrowserSession, String> {
    let mut cfg = SessionConfig::for_profile(opts.profile);
    cfg.viewport = (opts.viewport_w, opts.viewport_h);
    cfg.fetch_stylesheets = opts.fetch_css;
    cfg.allow_http = opts.allow_http;
    cfg.https_only = !opts.allow_http;
    cfg.allow_local_http = true;
    cfg.block_trackers = opts.block_trackers;
    cfg.timeout_secs = opts.timeout_secs;
    cfg.max_response_bytes = opts.max_bytes;
    cfg.enable_js = opts.enable_js;
    cfg.js_memory_limit_mb = opts.js_mem_mb;
    cfg.js_timeout_ms = opts.js_timeout_ms;

    let mut session = BrowserSession::new(cfg);

    if let Some(ref blocklist_path) = opts.blocklist_file {
        let count = session
            .load_hosts_file(blocklist_path)
            .map_err(|e| format!("failed to load blocklist '{}': {}", blocklist_path, e))?;
        if opts.show_stats {
            eprintln!("loaded {} blocked domains from {}", count, blocklist_path);
        }
    }

    Ok(session)
}

fn run() -> Result<(), String> {
    let cfg = parse_args(env::args().skip(1))?;

    match cfg.mode {
        Mode::Help => {
            print!("{}", usage_text());
            Ok(())
        }
        Mode::Version => {
            println!("bareweb {}", VERSION);
            Ok(())
        }
        Mode::Dump { format, url } => {
            let mut session = build_session(&cfg.options)?;
            let nav_res = session.navigate(&url);
            if let Err(e) = nav_res {
                if cfg.options.show_stats {
                    eprint!("{}", format_stats(&session));
                }
                return Err(format!("failed to load '{}': {}", url, e));
            }
            let out = format_dump(&mut session, format)?;
            print!("{}", out);
            if cfg.options.show_stats {
                eprint!("{}", format_stats(&session));
            }
            Ok(())
        }
        Mode::Screenshot { out_path, url } => {
            let mut session = build_session(&cfg.options)?;
            let nav_res = session.navigate(&url);
            if let Err(e) = nav_res {
                if cfg.options.show_stats {
                    eprint!("{}", format_stats(&session));
                }
                return Err(format!("failed to load '{}': {}", url, e));
            }
            save_screenshot_with_chrome(&session, &out_path)?;
            if cfg.options.show_stats {
                eprint!("{}", format_stats(&session));
            }
            Ok(())
        }
        Mode::Agent => {
            let mut session = build_session(&cfg.options)?;
            run_stdio_loop(&mut session).map_err(|e| format!("agent stdio error: {}", e))?;
            if cfg.options.show_stats {
                eprint!("{}", format_stats(&session));
            }
            Ok(())
        }
        Mode::Serve { addr, token } => {
            let mut session = build_session(&cfg.options)?;
            run_http_server(&mut session, &addr, token).map_err(|e| e.to_string())
        }
        Mode::Mcp => {
            let mut session = build_session(&cfg.options)?;
            run_mcp_stdio_loop(&mut session).map_err(|e| format!("mcp stdio error: {}", e))?;
            if cfg.options.show_stats {
                eprint!("{}", format_stats(&session));
            }
            Ok(())
        }
        Mode::Interactive { url, gui } => {
            let mut session = build_session(&cfg.options)?;
            run_interactive(&mut session, url.as_deref(), gui)
        }
    }
}

fn main() {
    if let Err(msg) = run() {
        eprintln!("bareweb: error: {}", msg);
        process::exit(1);
    }
}
