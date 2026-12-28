//! `bareweb` — minimal, zero-Google, privacy-first browser CLI & AI-agent engine.

mod args;
mod gui;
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
use render::{format_dump, format_stats, save_screenshot};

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
        Mode::Dump { format, urls } => {
            if urls.len() == 1 {
                let mut session = build_session(&cfg.options)?;
                let url = &urls[0];
                let nav_res = session.navigate(url);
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
            } else {
                dump_batch(&cfg.options, format, &urls)
            }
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
            save_screenshot(&mut session, &out_path, cfg.options.screenshot_chrome)?;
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

fn dump_batch(opts: &Options, format: args::DumpFormat, urls: &[String]) -> Result<(), String> {
    let jobs = opts.jobs.max(1).min(urls.len());
    if jobs == 1 {
        let mut session = build_session(opts)?;
        for url in urls {
            session
                .navigate(url)
                .map_err(|e| format!("failed to load '{}': {}", url, e))?;
            let out = format_dump(&mut session, format)?;
            print!("{}", out);
        }
        if opts.show_stats {
            eprint!("{}", format_stats(&session));
        }
        return Ok(());
    }

    let mut outputs: Vec<Option<Result<String, String>>> = (0..urls.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let chunk = (urls.len() + jobs - 1) / jobs;
        let mut handles = Vec::new();
        for worker in 0..jobs {
            let start = worker * chunk;
            if start >= urls.len() {
                break;
            }
            let end = (start + chunk).min(urls.len());
            let slice = &urls[start..end];
            let opts = opts.clone();
            handles.push(scope.spawn(move || {
                let mut session = build_session(&opts)?;
                let mut local = Vec::with_capacity(slice.len());
                for url in slice {
                    session
                        .navigate(url)
                        .map_err(|e| format!("failed to load '{}': {}", url, e))?;
                    local.push(format_dump(&mut session, format)?);
                }
                Ok::<_, String>((start, local))
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(Ok((start, local))) => {
                    for (offset, item) in local.into_iter().enumerate() {
                        outputs[start + offset] = Some(Ok(item));
                    }
                }
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err("batch worker panicked".to_string()),
            }
        }
        Ok(())
    })?;

    for item in outputs {
        match item {
            Some(Ok(out)) => print!("{}", out),
            Some(Err(e)) => return Err(e),
            None => return Err("batch worker produced no output".to_string()),
        }
    }
    Ok(())
}

fn main() {
    if let Err(msg) = run() {
        eprintln!("bareweb: error: {}", msg);
        process::exit(1);
    }
}
