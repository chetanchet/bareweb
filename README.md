# bareweb

**bareweb** is a bare-minimum, zero-Google, low-resource, privacy-first web browser and headless AI-agent engine written in pure Rust (`std`-only across the workspace).

It intentionally ships **no Chromium, no Blink, no V8, no Skia, no fontconfig, no GTK/Qt, no telemetry, and zero external crates.io dependencies** (using the system OpenSSL TLS library for strict-verified HTTPS, system `libz` / `libbrotlidec` for HTTP content decoding, and an opt-in vendored core build of MIT-licensed **QuickJS-ng `v0.18.0`** for JavaScript — **disabled by default** in the `privacy` profile).

---

## Architecture

Six compact workspace crates, each pure Rust `std` with zero external Cargo dependencies:

| Crate | Purpose | External Deps |
|---|---|---|
| `bareweb-dom` | Arena-based DOM (with mutation/fragment helpers), HTML5-style recovery parser, CSS parser/cascade, selector engine, snapshot/Markdown/agent extractor, form submission builder | None (`std` only) |
| `bareweb-layout` | CPU-only block/inline/flex layout engine, built-in bitmap font, RGBA8 software framebuffer, hit-testing, chrome bar, pure-Rust PNG & PPM encoders; optional `--features visual` FreeType/Fontconfig fonts and libpng/libjpeg image decoding | None (`std` only; visual feature links system fonts/image libs) |
| `bareweb-js` | Opt-in sandboxed **QuickJS-ng `v0.18.0`** engine (vendored core only; NO `quickjs-libc`/`os`/`std`) with live DOM/Web API bridge, timers, in-memory storage, and `bareweb-net`-routed `fetch()` | None (`std` only; vendored MIT C core) |
| `bareweb-net` | Privacy-first HTTP/1.1 + HTTPS client (strict TLS cert/SNI/hostname verification), gzip/deflate/brotli decoding, charset detection, built-in tracker/ad blocklist, tracking query parameter stripper, in-memory cookie jar, `file://` & `data:` support | None (`std` only; system `libssl`/`libcrypto`/`libz`/`libbrotlidec`) |
| `bareweb-agent` | RFC 8259 JSON parser/serializer, stateful `BrowserSession` (history, navigation, click/fill/submit, CSS fetching, screenshots, opt-in JS), JSON-RPC stdio loop, loopback-only HTTP control API, MCP stdio server | None (`std` only) |
| `bareweb-cli` | `bareweb` binary: hand-written arg parser, interactive terminal browser (single-key TTY / line prompt), headless dump/screenshot/agent/serve modes, `bareweb mcp` | None (`std` only) |

---

## Security & Privacy Guarantees

- **Zero Google / Big-Tech dependencies**: No Chromium, V8, Skia, protobuf, googleapis, WebView, or Chrome user-agent fingerprint (`BareWeb/0.1 (Minimal Privacy Browser)`).
- **Runtime profiles (`--profile privacy|compat`)**: `privacy` is the default and keeps the strict policy below. `compat` is for real-web and automation workloads: sandboxed QuickJS-ng is on by default (same 16 MiB heap, 200 ms timeout, and zero-OS-bindings sandbox), HTTP uses a compatible User-Agent without DNT/GPC, and HTTPS-only / tracker blocking / tracking-parameter stripping / third-party cookie blocking are relaxed. Explicit flags such as `--js`, `--no-js`, `--allow-http`, `--https-only`, `--block`, and `--no-block` still override the selected profile.
- **JavaScript OFF by default in `privacy` (opt-in sandboxed QuickJS-ng `v0.18.0`)**: Without `--js`, `<script>` tags are never executed, never leaked into rendered text or snapshots, and no JS runtime is allocated. When `--js` is passed (or `--profile compat` is selected):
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
- **HTTP compression and charset decoding**: Requests advertise `Accept-Encoding: gzip, deflate, br`. gzip/deflate are decoded with system `libz` and brotli with system `libbrotlidec`. Decompressed bodies are still capped by `--max-bytes` to limit decompression bombs. HTML/text is decoded from BOM, `Content-Type` charset, and `<meta charset>` / `<meta http-equiv="Content-Type">`, supporting UTF-8, ISO-8859-1/Latin-1, and Windows-1252, with UTF-8 lossy fallback.
- **Hard resource limits**: Configurable response byte cap (`--max-bytes`, default 8 MiB), network timeout (`--timeout`, default 15 s), redirect cap (10 hops), JSON nesting depth limit, decompressed-body cap, and loopback-only `--serve` binding by default.

---

## Building

Requires a minimal Rust stable toolchain (edition 2021) plus system OpenSSL, zlib, and brotli development headers/libraries (`libssl-dev`, `zlib1g-dev`, `libbrotli-dev` on Debian/Ubuntu).

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
cargo test --workspace
```

The default release build stays **zero crates.io dependencies**, uses the built-in 8x16 bitmap font, and paints `[img: alt]` placeholders. CSS Flexbox layout is included in both builds.

Opt-in visual rendering (real system fonts + PNG/JPEG screenshots) needs FreeType, Fontconfig, libpng, and libjpeg development packages (`libfreetype-dev`, `libfontconfig1-dev`, `libpng-dev`, `libjpeg-dev`) and a system font such as DejaVu:

```bash
cargo build --release --features visual
cargo test --workspace --features visual
```

`--features visual` still uses **zero crates.io crates**; it links those system libraries only when the feature is enabled. If no usable system font is found, layout and painting fall back to the bitmap font. Image fetch/decode failures fall back to `[img: alt]`.

Binary output: `target/release/bareweb` (built with `opt-level = 3`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`). Head-to-head numbers against Blood Browser are in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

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
bareweb --headless --dump markdown -j 4 https://example.org/a https://example.org/b
bareweb --headless --dump agent https://example.org --stats
bareweb --headless --dump json https://example.org
bareweb --headless --dump links file:///path/to/page.html
bareweb --profile compat --headless --dump text https://example.org
```

### Headless screenshot (PNG or PPM)

Renders using the CPU-only software framebuffer, including a minimal chrome bar showing URL, TLS status, and blocked tracker count. The default binary uses the built-in bitmap font and `[img: alt]` placeholders. A `--features visual` binary rasterizes system TrueType/OpenType fonts (honoring `font-size`, `font-weight`, and generic `font-family`) and decodes `<img>` PNG/JPEG resources (`data:`, `file://`, and HTTP(S) under the active privacy policy, tracker blocking, and `--max-bytes`):

```bash
bareweb --headless --screenshot out.png file:///path/to/page.html
bareweb --headless --screenshot out.ppm --viewport 1280x720 https://example.org
```

### Opt-in JavaScript (`--js`)

```bash
# Default: JS is OFF
bareweb --headless --dump text --stats file:///path/to/tests/fixtures/calculator.html

# Opt-in sandboxed QuickJS-ng with custom resource limits
bareweb --js --js-mem 16 --js-timeout 200 --headless --dump agent --stats file:///path/to/tests/fixtures/calculator.html

# Compatibility profile enables the same sandboxed engine by default
bareweb --profile compat --headless --dump agent --stats file:///path/to/tests/fixtures/calculator.html

# Interactive calculator with live JS DOM updates
bareweb --js file:///path/to/tests/fixtures/calculator.html
```

### Headless AI-agent JSON-RPC over stdio

```bash
bareweb --headless --agent
# Or with opt-in sandboxed JS:
bareweb --js --js-mem 16 --js-timeout 200 --headless --agent
# Compatibility profile turns sandboxed JS on by default:
bareweb --profile compat --headless --agent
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
{"id":1,"method":"navigate","params":{"url":"file:///path/to/tests/fixtures/calculator.html"}}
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
bareweb --profile compat --headless --serve 127.0.0.1:8765 --token secret123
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

### MCP server (`bareweb mcp`)

`bareweb mcp` runs a Model Context Protocol server over stdio so Cursor, Claude Code, Codex, and other MCP clients can drive the same `bareweb-agent` session. Messages are newline-delimited JSON-RPC 2.0. **stdout is reserved for MCP**; logs and `--stats` go to stderr. `--profile privacy|compat` and `--js` / `--no-js` work the same way as the other headless modes.

```bash
bareweb mcp
bareweb mcp --profile compat
bareweb mcp --profile privacy --js
bareweb mcp --profile compat --no-js --viewport 1280x720
```

Exposed tools: `navigate`, `back`, `forward`, `reload`, `snapshot`, `click`, `fill`, `submit`, `extract_links`, `extract_text`, `set_viewport`, `screenshot`, `eval`, `console`, `wait_timers`, `stats`, `cookies_clear`, `block_domain`.

`screenshot` returns standard MCP image content (`type: "image"`, base64 PNG, `mimeType: "image/png"`) unless `path` is set, in which case the image is written to that `.png` / `.ppm` file.

Cursor (`.cursor/mcp.json` or Settings → MCP):

```json
{
  "mcpServers": {
    "bareweb": {
      "command": "/absolute/path/to/bareweb",
      "args": ["mcp", "--profile", "privacy"]
    }
  }
}
```

Claude Code:

```bash
claude mcp add bareweb -- /absolute/path/to/bareweb mcp --profile privacy
```

Or in project `.mcp.json`:

```json
{
  "mcpServers": {
    "bareweb": {
      "command": "/absolute/path/to/bareweb",
      "args": ["mcp", "--profile", "compat"]
    }
  }
}
```

Use `--profile compat` when the client needs sandboxed JavaScript by default.

### Privacy & Security Flags

| Flag | Default | Description |
|---|---|---|
| `--profile privacy\|compat` | `privacy` | Select privacy-first or compatibility/automation defaults |
| `--allow-http` | off in `privacy` | Relax HTTPS-only for non-localhost hosts |
| `--https-only` | on in `privacy` | Force HTTPS-only even in `--profile compat` |
| `--no-block` | off (blocking ON in `privacy`) | Disable built-in tracker/ad/telemetry blocking |
| `--block` | on in `privacy` | Re-enable tracker blocking in `--profile compat` |
| `--blocklist <file>` | none | Load additional hosts/domains to block |
| `--no-css` | off (CSS ON) | Skip fetching external `<link rel="stylesheet">` files |
| `--js` | off in `privacy` | Enable sandboxed QuickJS-ng engine |
| `--no-js` | off | Disable JavaScript even in `--profile compat` |
| `--js-mem <mb>` | `16` | QuickJS-ng heap memory limit in MB |
| `--js-timeout <ms>` | `200` | QuickJS-ng per-turn execution timeout in ms |
| `--viewport <WxH>` | `1024x768` | Layout viewport dimensions |
| `-j, --jobs <N>` | `1` | Parallel workers for multi-URL `--dump` (1..=64) |
| `--timeout <secs>` | `15` | Network timeout in seconds |
| `--max-bytes <n>` | `8388608` | Maximum response body size in bytes |
| `--stats` | off | Print security/privacy & RSS memory stats to stderr |
| `--gui` | off | Prints pure-terminal build notice and continues in terminal mode |
| `mcp` | — | Run a stdio MCP server (`bareweb mcp [--profile privacy\|compat] [--js\|--no-js]`) |
| `--help` / `--version` | — | Show help or version |

---

## Verified Metrics

Measured on `x86_64-unknown-linux-gnu` with `rustc 1.83.0` (`opt-level = 3`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`). Full head-to-head methodology is in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

| Metric | Value |
|---|---|
| External Cargo dependencies | **0** (all 6 crates pure `std` Rust + vendored MIT QuickJS-ng `v0.18.0` core) |
| Stripped release binary (`cargo build --release`) | **2.48 MB** (2,480,680 bytes); default build does not link FreeType/Fontconfig/libpng/libjpeg |
| Stripped visual release binary (`cargo build --release --features visual`) | **2.51 MB** (2,505,256 bytes); additionally links `libfreetype`, `libfontconfig`, `libpng16`, `libjpeg` |
| Headless RSS memory (`privacy`, JS OFF, `tests/fixtures/calculator.html`) | **4,680 KB** (~4.6 MB) |
| Headless RSS memory (`--profile compat`, JS ON, `tests/fixtures/calculator.html`) | **6,620 KB** (~6.5 MB; QuickJS heap: `299,544` bytes) |
| Unit tests (`cargo test --workspace`) | **103 passed, 0 failed** (`bareweb-dom`: 20, `bareweb-net`: 21, `bareweb-cli`: 16, `bareweb-layout`: 15, `bareweb-js`: 11, `bareweb-agent`: 20) |
| Unit tests (`cargo test --workspace --features visual`) | **106 passed, 0 failed** (default suite plus visual font and PNG/JPEG blit coverage) |
| Compiler warnings | **0** (Rust + `c/shim.c` / visual `c/visual.c` `-Wall -Wextra -Werror`) |
| Linked shared libraries (default) | `libm.so.6`, `libssl.so.3`, `libcrypto.so.3`, `libz.so.1`, `libbrotlidec.so.1`, `libbrotlicommon.so.1`, `libgcc_s.so.1`, `libc.so.6` |
