# bareweb

**bareweb** is a bare-minimum, zero-Google, low-resource, privacy-first web browser and headless AI-agent engine written in pure Rust (`std`-only across the workspace).

It intentionally ships **no Chromium, no Blink, no V8, no Skia, no fontconfig, no GTK/Qt, no telemetry, and zero external crates.io dependencies** (using only the system OpenSSL TLS library for strict-verified HTTPS and an opt-in vendored core build of MIT-licensed **QuickJS-ng `v0.18.0`** for JavaScript — **disabled by default**).

---

## Architecture

Six compact workspace crates, each pure Rust `std` with zero external Cargo dependencies:

| Crate | Purpose | External Deps |
|---|---|---|
| `bareweb-dom` | Arena-based DOM (with mutation/fragment helpers), HTML5-style recovery parser, CSS parser/cascade, selector engine, snapshot/Markdown/agent extractor, form submission builder | None (`std` only) |
| `bareweb-layout` | CPU-only block/inline layout engine, built-in bitmap font, RGBA8 software framebuffer, hit-testing, chrome bar, pure-Rust PNG & PPM encoders | None (`std` only) |
| `bareweb-js` | Opt-in sandboxed **QuickJS-ng `v0.18.0`** engine (vendored core only; NO `quickjs-libc`/`os`/`std`) with live DOM/Web API bridge, timers, in-memory storage, and `bareweb-net`-routed `fetch()` | None (`std` only; vendored MIT C core) |
| `bareweb-net` | Privacy-first HTTP/1.1 + HTTPS client (strict TLS cert/SNI/hostname verification), built-in tracker/ad blocklist, tracking query parameter stripper, in-memory cookie jar, `file://` & `data:` support | None (`std` only; system `libssl`/`libcrypto`) |
| `bareweb-agent` | RFC 8259 JSON parser/serializer, stateful `BrowserSession` (history, navigation, click/fill/submit, CSS fetching, screenshots, opt-in JS), JSON-RPC stdio loop, loopback-only HTTP control API | None (`std` only) |
| `bareweb-cli` | `bareweb` binary: hand-written arg parser, interactive terminal browser (single-key TTY / line prompt), headless dump/screenshot/agent/serve modes | None (`std` only) |

---

## Security & Privacy Guarantees

- **Zero Google / Big-Tech dependencies**: No Chromium, V8, Skia, protobuf, googleapis, WebView, or Chrome user-agent fingerprint (`BareWeb/0.1 (Minimal Privacy Browser)`).
- **JavaScript OFF by default (opt-in sandboxed QuickJS-ng `v0.18.0`)**: Without `--js`, `<script>` tags are never executed, never leaked into rendered text or snapshots, and no JS runtime is allocated. When `--js` is passed:
  - Vendored core engine only (`vendor/quickjs-ng/`, MIT license) — **no `quickjs-libc`, no `os`, no `std`, no filesystem or process access**.
  - Fresh isolated realm (`reset()`) on every navigation/back/forward/reload so pages cannot leak globals or listeners across origins.
  - Hard **memory limit** (`--js-mem`, default **16 MiB**) and **stack limit** (512 KiB).
  - Wall-clock **interrupt timeout** (`--js-timeout`, default **200 ms** per script/event turn) kills infinite loops cleanly.
  - `fetch()` and external `<script src="...">` are routed **strictly through `bareweb-net`** (tracker blocklist, HTTPS-only, response byte cap, third-party cookie blocking).
  - `localStorage` and `sessionStorage` are **strictly in-memory per origin** (never written to disk).
  - `console.log`/`info`/`warn`/`error`/`debug` output is captured in a **bounded ring buffer** (max 256 entries), never written raw to stdout (keeping `--headless --agent` JSON-RPC clean).
- **No telemetry or background requests**: Only fetches explicitly requested resources.
- **HTTPS-only by default**: Plain `http://` to non-localhost hosts is refused unless `--allow-http` is explicitly passed. `127.0.0.1`, `localhost`, and `[::1]` are allowed over HTTP for local dev/testing. Every redirect hop re-checks both HTTPS policy and the tracker blocklist.
- **Strict TLS verification**: Verifies certificates, hostname, and SNI (`SSL_VERIFY_PEER`, `SSL_set_tlsext_host_name`, `X509_VERIFY_PARAM_set1_host`).
- **Built-in tracker/ad/telemetry blocker (ON by default)**: Blocks known analytics, ad networks, fingerprinting, and tracking domains (exact match + subdomain suffix). Disable explicitly with `--no-block` or extend with `--blocklist <hosts-file>`.
- **Tracking query parameter stripping (ON by default)**: Strips `utm_*`, `fbclid`, `gclid`, `yclid`, `mc_cid`, `mc_eid`, `msclkid`, `_hsenc`, `_hsmi`, `mkt_tok`, `igshid`, `ref_src`, `ref_url`, `spm`, etc.
- **In-memory cookies only**: Third-party cookies are blocked by default. Nothing is written to disk (no history, cookies, or cache).
- **Cross-origin `Referer` suppression**: Sends `DNT: 1` and `Sec-GPC: 1`, and never leaks cross-origin `Referer` headers.
- **Hard resource limits**: Configurable response byte cap (`--max-bytes`, default 8 MiB), network timeout (`--timeout`, default 15 s), redirect cap (10 hops), JSON nesting depth limit, `Accept-Encoding: identity` (no decompression bombs), and loopback-only `--serve` binding by default.

---

## Building

Requires a minimal Rust stable toolchain (edition 2021) and system OpenSSL dev headers/libraries.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
cargo test --workspace
```

Binary output: `target/release/bareweb` (built with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`).

---

## Usage

### Interactive terminal browser

```bash
bareweb https://example.org
bareweb file:///path/to/page.html
```

In a TTY, single-key navigation is active (`b` back, `r` reload, `l` list links, `t` toggle text/markdown/agent view, `i` info/stats, `j`/`k`/arrows/space/`u` scroll, `q` quit). Prefix or type `g`, `c`, `f`, `s`, `p`, or a digit to enter a command line; when stdin is piped (non-TTY), a clean line-command prompt is used.

Interactive commands:
- `g <url>` — navigate to URL
- `<N>` or `c <ref>` — click numbered link/button `[N]` (reflects JS DOM mutations when `--js` is enabled)
- `f <ref> <value>` — fill input/textarea/checkbox `[ref]`
- `s <ref>` — submit form containing element `[ref]`
- `js <expr>` — evaluate a JavaScript expression (requires `--js`)
- `console [clear]` — print (or clear) captured JS console logs
- `wait [ms]` — flush JS timers up to `ms` (default `100`, requires `--js`)
- `b` / `fw` / `r` — back / forward / reload
- `l` — list numbered links
- `p <file.png|file.ppm>` — save screenshot with browser chrome bar
- `t` — toggle view (`text` / `markdown` / `agent`)
- `info` / `stats` — print security, privacy, JS, DOM, and RSS memory stats
- `clear` — clear in-memory cookies (and JS storage when `--js` is enabled)
- `h` / `help` / `?` — show command list
- `q` / `quit` — exit

### Headless dump

```bash
bareweb --headless --dump text https://example.org
bareweb --headless --dump markdown https://example.org
bareweb --headless --dump agent https://example.org --stats
bareweb --headless --dump json https://example.org
bareweb --headless --dump links file:///path/to/page.html
```

### Headless screenshot (PNG or PPM)

Renders using the CPU-only software framebuffer and built-in bitmap font, including a minimal chrome bar showing URL, TLS status, and blocked tracker count:

```bash
bareweb --headless --screenshot out.png file:///path/to/page.html
bareweb --headless --screenshot out.ppm --viewport 1280x720 https://example.org
```

### Opt-in JavaScript (`--js`)

```bash
# Default: JS is OFF
bareweb --headless --dump text --stats file:///path/to/calculator.html

# Opt-in sandboxed QuickJS-ng with custom resource limits
bareweb --js --js-mem 16 --js-timeout 200 --headless --dump agent --stats file:///path/to/calculator.html

# Interactive calculator with live JS DOM updates
bareweb --js file:///path/to/calculator.html
```

### Headless AI-agent JSON-RPC over stdio

```bash
bareweb --headless --agent
# Or with opt-in sandboxed JS:
bareweb --js --js-mem 16 --js-timeout 200 --headless --agent
```

Example JSON-lines requests (stdin) — responses are single-line JSON (stdout):

```json
{"id":1,"method":"navigate","params":{"url":"file:///path/to/page.html"}}
{"id":2,"method":"snapshot","params":{"format":"agent"}}
{"id":3,"method":"fill","params":{"ref":1,"value":"hello"}}
{"id":4,"method":"submit","params":{"ref":1}}
{"id":5,"method":"click","params":{"ref":2}}
{"id":6,"method":"extract_links"}
{"id":7,"method":"screenshot","params":{"path":"/tmp/page.png"}}
{"id":8,"method":"eval","params":{"code":"document.title"}}
{"id":9,"method":"console","params":{"clear":false}}
{"id":10,"method":"wait_timers","params":{"ms":100}}
{"id":11,"method":"stats"}
{"id":12,"method":"back"}
{"id":13,"method":"forward"}
{"id":14,"method":"quit"}
```

Example driving `calculator.html` via `--js --headless --agent` (buttons `7`, `+`, `5`, `=` then reading `#display.value`):

```json
{"id":1,"method":"navigate","params":{"url":"file:///home/chetanchet9/pro/test/calculator.html"}}
{"id":2,"method":"click","params":{"text":"7"}}
{"id":3,"method":"click","params":{"text":"+"}}
{"id":4,"method":"click","params":{"text":"5"}}
{"id":5,"method":"click","params":{"text":"="}}
{"id":6,"method":"eval","params":{"code":"document.getElementById('display').value"}}
{"id":7,"method":"wait_timers","params":{"ms":1600}}
{"id":8,"method":"console"}
{"id":9,"method":"quit"}
```

Simple shorthand `{ "cmd": "navigate", "url": "..." }` is also supported.

### Loopback HTTP control API for AI agents

```bash
bareweb --headless --serve 127.0.0.1:8765 --token secret123
```

Non-loopback bind addresses (e.g. `0.0.0.0:8765`) are refused by default.

```bash
curl -H "Authorization: Bearer secret123" http://127.0.0.1:8765/health
curl -H "Authorization: Bearer secret123" http://127.0.0.1:8765/snapshot
curl -X POST http://127.0.0.1:8765/rpc \
  -H "Authorization: Bearer secret123" \
  -H "Content-Type: application/json" \
  -d '{"id":1,"method":"navigate","params":{"url":"file:///path/to/page.html"}}'
```

### Privacy & Security Flags

| Flag | Default | Description |
|---|---|---|
| `--allow-http` | off | Relax HTTPS-only for non-localhost hosts |
| `--no-block` | off (blocking ON) | Disable built-in tracker/ad/telemetry blocking |
| `--blocklist <file>` | none | Load additional hosts/domains to block |
| `--no-css` | off (CSS ON) | Skip fetching external `<link rel="stylesheet">` files |
| `--js` | off | Enable opt-in sandboxed QuickJS-ng engine (disabled by default) |
| `--js-mem <mb>` | `16` | QuickJS-ng heap memory limit in MB |
| `--js-timeout <ms>` | `200` | QuickJS-ng per-turn execution timeout in ms |
| `--viewport <WxH>` | `1024x768` | Layout viewport dimensions |
| `--timeout <secs>` | `15` | Network timeout in seconds |
| `--max-bytes <n>` | `8388608` | Maximum response body size in bytes |
| `--stats` | off | Print security/privacy & RSS memory stats to stderr |
| `--gui` | off | Prints pure-terminal build notice and continues in terminal mode |
| `--help` / `--version` | — | Show help or version |

---

## Verified Metrics

Measured on `aarch64-unknown-linux-gnu` with `rustc 1.100.1` (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`):

| Metric | Value |
|---|---|
| External Cargo dependencies | **0** (all 6 crates pure `std` Rust + vendored MIT QuickJS-ng `v0.18.0` core) |
| Stripped release binary (`target/release/bareweb`) | **1.7 MB** (1,774,384 bytes; was 645 KB pre-QuickJS) |
| Headless RSS memory (JS OFF, `calculator.html`) | **4,624 KB** (~4.5 MB) |
| Headless RSS memory (`--js` ON, `calculator.html`) | **6,196 KB** (~6.1 MB; QuickJS heap: `287,492` bytes) |
| Unit tests (`cargo test --workspace`) | **74 passed, 0 failed** (`bareweb-dom`: 19, `bareweb-net`: 14, `bareweb-cli`: 11, `bareweb-layout`: 10, `bareweb-js`: 10, `bareweb-agent`: 10) |
| Compiler warnings | **0** (Rust + `c/shim.c` `-Wall -Wextra -Werror`) |
| Linked shared libraries | `libm.so.6`, `libssl.so.3`, `libcrypto.so.3`, `libgcc_s.so.1`, `libc.so.6` (+ OpenSSL's `libz.so.1`, `libzstd.so.1`) |
