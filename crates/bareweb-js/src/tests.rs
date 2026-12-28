use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use bareweb_dom::parse_html;
use bareweb_net::{HttpClient, PrivacyPolicy};

use crate::{JsConfig, JsError, JsRuntime};

fn make_client(allow_plain_http_localhost: bool) -> HttpClient {
    let mut policy = PrivacyPolicy::default();
    policy.https_only = !allow_plain_http_localhost;
    policy.allow_local_http = true;
    HttpClient::new(policy)
}

#[test]
fn basic_eval_es2023_and_promises() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    let sum = rt
        .eval(&mut doc, &mut client, "https://example.com/", "2 + 40")
        .expect("eval arithmetic");
    assert_eq!(sum, "42");

    // ES2023 Array.prototype.findLast / toSorted / optional chaining
    let es2023 = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            "([3, 1, 2].toSorted().join(',') + ':' + [10, 20, 30].findLast(x => x < 25))",
        )
        .expect("eval es2023");
    assert_eq!(es2023, "1,2,3:20");

    // Promise microtasks drain automatically before eval returns
    rt.eval(
        &mut doc,
        &mut client,
        "https://example.com/",
        "globalThis.resolved = 'pending'; Promise.resolve('ok').then(v => { globalThis.resolved = v; });",
    )
    .expect("eval promise");
    let resolved = rt
        .eval(&mut doc, &mut client, "https://example.com/", "globalThis.resolved")
        .expect("read resolved");
    assert_eq!(resolved, "ok");
}

#[test]
fn dom_queries_mutation_classlist_style_and_inner_html() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html(
        r#"<html><head><title>Old</title></head><body><div id="app" class="root"><span>Hi</span></div></body></html>"#,
    );
    let mut client = make_client(false);

    let out = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            r##"
            document.title = "New Title";
            const app = document.getElementById("app");
            app.classList.add("active", "ready");
            app.classList.remove("root");
            const hasActive = app.classList.contains("active");
            app.style.display = "none";
            app.style.backgroundColor = "red";
            app.dataset.userId = "42";

            const p = document.createElement("p");
            p.id = "note";
            p.textContent = "Dynamic paragraph";
            app.appendChild(p);

            const box = document.createElement("div");
            box.innerHTML = "<b>Bold</b> text";
            app.appendChild(box);

            const sameObj = document.getElementById("app") === app;
            JSON.stringify({
                title: document.title,
                hasActive,
                className: app.className,
                display: app.style.display,
                bg: app.style.backgroundColor,
                dataAttr: app.getAttribute("data-user-id"),
                sameObj,
                noteText: document.querySelector("#note").textContent,
                boxHtml: box.innerHTML,
            });
            "##,
        )
        .expect("dom eval");

    assert_eq!(doc.title(), "New Title");
    assert!(out.contains(r#""title":"New Title""#), "got: {out}");
    assert!(out.contains(r#""hasActive":true"#), "got: {out}");
    assert!(out.contains(r#""className":"active ready""#), "got: {out}");
    assert!(out.contains(r#""display":"none""#), "got: {out}");
    assert!(out.contains(r#""bg":"red""#), "got: {out}");
    assert!(out.contains(r#""dataAttr":"42""#), "got: {out}");
    assert!(out.contains(r#""sameObj":true"#), "got: {out}");
    assert!(out.contains(r#""noteText":"Dynamic paragraph""#), "got: {out}");
    assert!(out.contains(r#""boxHtml":"<b>Bold</b> text""#), "got: {out}");

    let app_id = doc.query_selector("#app").expect("find #app");
    assert_eq!(doc.attr(app_id, "data-user-id"), Some("42"));
    assert_eq!(
        doc.attr(app_id, "style"),
        Some("display: none; background-color: red")
    );
    assert!(doc.query_selector("#note").is_some());
}

#[test]
fn calculator_html_simulation_and_timer_clear() {
    let html = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/calculator.html"
    ));
    let mut doc = parse_html(html);
    let mut client = make_client(false);
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");

    let stats = rt.execute_page_scripts(&mut doc, &mut client, "file:///calculator.html");
    assert_eq!(stats.scripts_run, 1);
    assert_eq!(stats.scripts_failed, 0);

    let find_button = |doc: &bareweb_dom::Document, label: &str| {
        doc.find_all_by_tag("button")
            .into_iter()
            .find(|&id| doc.text_content(id).trim() == label)
            .unwrap_or_else(|| panic!("button '{label}' not found"))
    };

    let display_id = doc.query_selector("#display").expect("find #display");
    let btn_7 = find_button(&doc, "7");
    let btn_plus = find_button(&doc, "+");
    let btn_5 = find_button(&doc, "5");
    let btn_eq = find_button(&doc, "=");
    let btn_c = find_button(&doc, "C");

    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_7).unwrap();
    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_plus).unwrap();
    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_5).unwrap();
    assert_eq!(doc.attr(display_id, "value"), Some("7+5"));

    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_eq).unwrap();
    assert_eq!(doc.attr(display_id, "value"), Some("12"));

    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_c).unwrap();
    assert_eq!(doc.attr(display_id, "value"), Some(""));

    // Invalid expression -> "Error" -> clears after 1500ms timer
    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_plus).unwrap();
    rt.dispatch_click(&mut doc, &mut client, "file:///calculator.html", btn_eq).unwrap();
    assert_eq!(doc.attr(display_id, "value"), Some("Error"));
    assert!(rt.has_pending_timers());

    let fired = rt.flush_timers(&mut doc, &mut client, "file:///calculator.html", 1700);
    assert_eq!(fired, 1);
    assert_eq!(doc.attr(display_id, "value"), Some(""));
    assert!(!rt.has_pending_timers());
}

#[test]
fn event_listener_bubbling_and_prevent_default() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html(
        r#"<html><body>
            <div id="outer"><button id="inner">Go</button></div>
            <form id="f"><input id="name" type="text" value=""></form>
        </body></html>"#,
    );
    let mut client = make_client(false);

    rt.eval(
        &mut doc,
        &mut client,
        "https://example.com/",
        r#"
        globalThis.log = [];
        const outer = document.getElementById("outer");
        const inner = document.getElementById("inner");
        outer.addEventListener("click", (e) => {
            log.push("outer:" + e.target.id);
        });
        inner.addEventListener("click", (e) => {
            log.push("inner:" + e.target.id);
            e.preventDefault();
        });
        const inp = document.getElementById("name");
        inp.addEventListener("input", () => log.push("input:" + inp.value));
        inp.addEventListener("change", () => log.push("change:" + inp.value));
        document.getElementById("f").addEventListener("submit", (e) => {
            log.push("submit");
            e.preventDefault();
        });
        "#,
    )
    .expect("setup listeners");

    let inner = doc.query_selector("#inner").unwrap();
    let prevented = rt.dispatch_click(&mut doc, &mut client, "https://example.com/", inner).unwrap();
    assert!(prevented, "click should report preventDefault()");

    let inp = doc.query_selector("#name").unwrap();
    doc.set_attr(inp, "value", "alice");
    rt.dispatch_input(&mut doc, &mut client, "https://example.com/", inp).unwrap();

    let form = doc.query_selector("#f").unwrap();
    let submit_prevented = rt.dispatch_submit(&mut doc, &mut client, "https://example.com/", form).unwrap();
    assert!(submit_prevented, "submit should report preventDefault()");

    let log = rt
        .eval(&mut doc, &mut client, "https://example.com/", "log.join('|')")
        .expect("read log");
    assert_eq!(
        log,
        "inner:inner|outer:inner|input:alice|change:alice|submit"
    );
}

#[test]
fn fetch_allows_localhost_and_blocks_tracker() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind localhost");
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            if req.starts_with("GET /api/data") {
                let body = r#"{"ok":true,"msg":"hello"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req.starts_with("GET /app.js") {
                let body = "window.extRan = 'from-server';";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/javascript\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let base_url = format!("http://127.0.0.1:{}/", addr.port());
    let mut doc = parse_html(
        r#"<html><body>
            <script type="application/ld+json">{"@type":"Thing"}</script>
            <script src="/app.js" defer></script>
            <script src="https://google-analytics.com/analytics.js"></script>
        </body></html>"#,
    );
    let mut client = make_client(false);
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");

    let stats = rt.execute_page_scripts(&mut doc, &mut client, &base_url);
    assert_eq!(stats.scripts_run, 1, "only /app.js should run");
    assert_eq!(stats.scripts_blocked, 1, "tracker script must be blocked");

    let ext = rt
        .eval(&mut doc, &mut client, &base_url, "window.extRan")
        .expect("check extRan");
    assert_eq!(ext, "from-server");

    rt.eval(
        &mut doc,
        &mut client,
        &base_url,
        r#"
        globalThis.localRes = "";
        globalThis.trackerErr = "";
        fetch("/api/data")
            .then(r => r.json())
            .then(d => { globalThis.localRes = d.msg; });
        fetch("https://google-analytics.com/collect")
            .then(() => { globalThis.trackerErr = "UNEXPECTED_SUCCESS"; })
            .catch(e => { globalThis.trackerErr = String(e.message); });
        "#,
    )
    .expect("eval fetch");

    let local_res = rt
        .eval(&mut doc, &mut client, &base_url, "globalThis.localRes")
        .expect("read localRes");
    let tracker_err = rt
        .eval(&mut doc, &mut client, &base_url, "globalThis.trackerErr")
        .expect("read trackerErr");

    assert_eq!(local_res, "hello");
    assert!(
        tracker_err.to_ascii_lowercase().contains("blocked"),
        "expected tracker block error, got: {tracker_err}"
    );
    assert_eq!(rt.stats().fetch_requests, 2);
    assert_eq!(rt.stats().fetch_blocked, 1);

    let _ = handle.join();
}

#[test]
fn infinite_loop_killed_by_timeout_and_runtime_recovers() {
    let mut cfg = JsConfig::default();
    cfg.timeout_ms = 50;
    let mut rt = JsRuntime::new(cfg).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    let err = rt
        .eval(&mut doc, &mut client, "https://example.com/", "while (true) {}")
        .expect_err("infinite loop must time out");
    assert_eq!(err, JsError::Timeout);

    // Runtime remains healthy afterwards
    let ok = rt
        .eval(&mut doc, &mut client, "https://example.com/", "10 + 5")
        .expect("runtime recovers after timeout");
    assert_eq!(ok, "15");
}

#[test]
fn memory_bomb_stopped_by_limit() {
    let mut cfg = JsConfig::default();
    cfg.memory_limit_bytes = 2 * 1024 * 1024; // 2 MiB
    cfg.timeout_ms = 500;
    let mut rt = JsRuntime::new(cfg).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    let err = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            "const a = []; let s = 'x'.repeat(1024); for (let i = 0; i < 10000; i++) { a.push(s + i); }",
        )
        .expect_err("memory bomb must fail");
    assert!(
        matches!(err, JsError::MemoryLimit | JsError::SyntaxOrRuntime(_)),
        "unexpected error: {err:?}"
    );
}

#[test]
fn no_os_or_std_modules_available() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    let check = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            "typeof os + ',' + typeof std + ',' + typeof require + ',' + typeof process",
        )
        .expect("check globals");
    assert_eq!(check, "undefined,undefined,undefined,undefined");
}

#[test]
fn local_storage_origin_isolation_and_console_ring_buffer() {
    let mut cfg = JsConfig::default();
    cfg.max_console_entries = 5;
    let mut rt = JsRuntime::new(cfg).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    rt.eval(
        &mut doc,
        &mut client,
        "https://alpha.example/page",
        "localStorage.setItem('token', 'alpha-secret');",
    )
    .expect("set alpha storage");

    // Same origin reads it even after reset()
    rt.reset().expect("reset runtime");
    let alpha_val = rt
        .eval(
            &mut doc,
            &mut client,
            "https://alpha.example/other",
            "localStorage.getItem('token')",
        )
        .expect("read alpha storage");
    assert_eq!(alpha_val, "alpha-secret");

    // Different origin must NOT see alpha's storage
    let beta_val = rt
        .eval(
            &mut doc,
            &mut client,
            "https://beta.example/page",
            "String(localStorage.getItem('token'))",
        )
        .expect("read beta storage");
    assert_eq!(beta_val, "null");

    // Console ring buffer capped at max_console_entries (5)
    rt.eval(
        &mut doc,
        &mut client,
        "https://beta.example/page",
        "for (let i = 0; i < 12; i++) console.log('m' + i);",
    )
    .expect("log 12 messages");
    assert_eq!(rt.console_logs().len(), 5);
    assert_eq!(rt.console_logs()[0], "[log] m7");
    assert_eq!(rt.console_logs()[4], "[log] m11");
}

#[test]
fn utilities_btoa_atob_url_and_search_params() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html("<html><body></body></html>");
    let mut client = make_client(false);

    let res = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/dir/page.html?a=1",
            r#"
            const enc = btoa("hello");
            const dec = atob(enc);
            const u = new URL("../next?x=42&y=hi#top", location.href);
            JSON.stringify({
                enc, dec,
                locHost: location.hostname,
                href: u.href,
                x: u.searchParams.get("x"),
                hash: u.hash,
                ua: navigator.userAgent,
                dnt: navigator.doNotTrack,
            });
            "#,
        )
        .expect("eval utils");

    assert!(res.contains(r#""enc":"aGVsbG8=""#), "got: {res}");
    assert!(res.contains(r#""dec":"hello""#), "got: {res}");
    assert!(res.contains(r#""locHost":"example.com""#), "got: {res}");
    assert!(
        res.contains(r#""href":"https://example.com/next?x=42&y=hi#top""#),
        "got: {res}"
    );
    assert!(res.contains(r#""x":"42""#), "got: {res}");
    assert!(res.contains(r##""hash":"#top""##), "got: {res}");
    assert!(res.contains(r#""ua":"BareWeb/0.1""#), "got: {res}");
    assert!(res.contains(r#""dnt":"1""#), "got: {res}");
}

#[test]
fn precompiled_bootstrap_supports_dom_and_reset() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html("<html><body><p id='x'>one</p></body></html>");
    let mut client = make_client(false);
    let first = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            "document.getElementById('x').textContent",
        )
        .expect("eval after bytecode bootstrap");
    assert_eq!(first, "one");

    rt.reset().expect("reset realm");
    let mut doc2 = parse_html("<html><body><p id='x'>two</p></body></html>");
    let second = rt
        .eval(
            &mut doc2,
            &mut client,
            "https://example.com/",
            "document.getElementById('x').textContent",
        )
        .expect("eval after reset");
    assert_eq!(second, "two");
}

#[test]
fn inline_module_script_wires_click_handler() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html(
        r##"<html><body>
            <button id="inc" type="button">Go</button>
            <span id="count">0</span>
            <script type="module">
              document.querySelector("#inc").addEventListener("click", () => {
                const el = document.querySelector("#count");
                el.textContent = String(Number(el.textContent) + 1);
              });
            </script>
        </body></html>"##,
    );
    let mut client = make_client(false);
    let stats = rt.execute_page_scripts(&mut doc, &mut client, "https://example.com/");
    assert_eq!(stats.scripts_failed, 0, "module failed: {:?}", stats.last_error);
    assert!(stats.scripts_run >= 1);
    let btn = doc.query_selector("#inc").unwrap();
    rt.dispatch_click(&mut doc, &mut client, "https://example.com/", btn)
        .unwrap();
    let count = doc.query_selector("#count").unwrap();
    assert_eq!(doc.text_content(count), "1");
}

#[test]
fn attach_shadow_open_exposes_shadow_root_queries() {
    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html(r#"<html><body><div id="host"></div></body></html>"#);
    let mut client = make_client(false);
    let out = rt
        .eval(
            &mut doc,
            &mut client,
            "https://example.com/",
            r##"
            const host = document.getElementById("host");
            const root = host.attachShadow({ mode: "open" });
            root.innerHTML = '<form id="sf"><input name="q"></form>';
            JSON.stringify({
              mode: root.mode,
              hostIsHost: root.host === host,
              openRoot: host.shadowRoot === root,
              form: !!root.querySelector("#sf"),
              byId: !!root.getElementById("sf"),
              lightQuery: document.querySelector("#sf") === null
            });
            "##,
        )
        .expect("shadow eval");
    assert!(out.contains(r#""mode":"open""#), "got {out}");
    assert!(out.contains(r#""openRoot":true"#), "got {out}");
    assert!(out.contains(r#""form":true"#), "got {out}");
    assert!(out.contains(r#""lightQuery":true"#), "got {out}");
}

#[test]
fn xhr_intl_and_dom_ready_populate_table() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind localhost");
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("/api/?f=schedule") {
                r#"{"schedule":[{"title":"PSYREN","time":"14:30"}]}"#
            } else {
                "<html></html>"
            };
            let ctype = if req.contains("/api/") {
                "application/json"
            } else {
                "text/html"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let mut rt = JsRuntime::new(JsConfig::default()).expect("init js runtime");
    let mut doc = parse_html(
        r#"<html><body><table id="schedule-table"></table></body></html>"#,
    );
    let mut client = make_client(true);
    let base_url = format!("http://127.0.0.1:{}/", addr.port());
    let out = rt
        .eval(
            &mut doc,
            &mut client,
            &base_url,
            r#"
            const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
            const xhr = new XMLHttpRequest();
            xhr.open("GET", "/api/?f=schedule&tz=" + tz);
            xhr.onload = function () {
              const data = JSON.parse(xhr.responseText);
              document.getElementById("schedule-table").innerHTML =
                "<tr><td>" + data.schedule[0].title + "</td><td>" + data.schedule[0].time + "</td></tr>";
            };
            xhr.send();
            document.getElementById("schedule-table").textContent + "|" + xhr.readyState + "|" + xhr.status;
            "#,
        )
        .expect("xhr eval");
    let _ = handle.join();
    assert!(out.contains("PSYREN"), "got {out}");
    assert!(out.contains("14:30"), "got {out}");
    assert!(out.contains("|4|200"), "got {out}");
}
