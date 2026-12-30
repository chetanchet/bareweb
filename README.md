<p align="center">
  <img src="docs/assets/banner.png" alt="bareweb — a 2.96 MB browser built from scratch in Rust" width="100%" />
</p>

<p align="center">
  <a href="https://chetanchet.github.io/bareweb/"><img src="https://img.shields.io/badge/docs-landing%20page-38BDF8.svg" alt="Live Landing Page" /></a>
  <a href="https://github.com/chetanchet/bareweb/actions/workflows/ci.yml"><img src="https://github.com/chetanchet/bareweb/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue.svg" alt="License: MIT / Apache-2.0" />
  <img src="https://img.shields.io/badge/Rust-2021-orange.svg?logo=rust" alt="Rust edition 2021" />
  <img src="https://img.shields.io/badge/crates.io%20deps-0-38BDF8.svg" alt="crates.io dependencies: 0" />
  <img src="https://img.shields.io/badge/binary-2.96%20MB-38BDF8.svg" alt="Binary: 2.96 MB" />
  <img src="https://img.shields.io/badge/MCP%20tools-18-38BDF8.svg" alt="MCP tools: 18" />
</p>

<p align="center">
  <b>bareweb</b> is a bare-minimum, privacy-first web browser and headless AI-agent engine written in Rust.<br/>
  No Chromium. No Blink. No V8. No telemetry. <b>Zero crates.io dependencies.</b><br/>
  <a href="https://chetanchet.github.io/bareweb/"><b>Explore the Interactive Landing Page →</b></a> ·
  <a href="docs/BENCHMARKS.md"><b>Benchmarks</b></a> ·
  <a href="#mcp-server-18-tools"><b>MCP Server</b></a> ·
  <a href="#architecture"><b>Architecture</b></a>
</p>

---

## Why bareweb?

- **2.96 MB stripped binary.** A release build is **2,961,224 bytes** (~9.3× smaller than Blood Browser v0.1.7's 27.46 MB) while including CSS Grid, tables, positioning, inline SVG, ES modules, open Shadow DOM, and modern Web APIs. Links only system OpenSSL, zlib, and brotli.
- **Zero crates.io dependencies.** All six workspace crates are pure Rust `std`, plus a vendored core build of MIT-licensed QuickJS-ng `v0.18.0` for JavaScript.
- **Built for AI agents and humans alike.** Ships an interactive TTY browser, optional runtime-loaded X11 GUI (`--gui`), headless dump/crawl/screenshot modes, a persistent JSON-RPC agent loop (`4,237 warm pages/s`), a hardened loopback HTTP API, and an **18-tool MCP server** (`bareweb mcp`).
- **Real layout & software rendering.** CSS Flexbox, Grid, tables, floats, positioning, `border-radius`, `opacity`, and inline `<svg>` are always enabled. `--features visual` adds FreeType/Fontconfig fonts, PNG/JPEG decoding, and optional WebP (`libwebp`).
- **Two clear profiles.** `compat` (default) enables lazy-initialized sandboxed JS for real-web automation; `privacy` disables JS, enforces HTTPS-only, strips tracking params, blocks trackers/third-party cookies, and sends DNT/GPC.

## Performance Benchmarks

<p align="center">
  <img src="docs/assets/benchmarks.png" alt="bareweb performance benchmarks — PRs #15–#18 optimization pass and Blood Browser v0.1.7 baseline" width="100%" />
</p>

### Latest Optimization Pass (PRs #15–#18)

Measured on Ubuntu 24.04 x86_64 (4× Intel Xeon) against a local HTTP/1.1 server; 1 warmup + 5-run median, stripped release build (`bbc7a44` → `e1a8ffe`).

| Workload | Baseline (`bbc7a44`) | After PRs #16–#18 | Speedup |
|---|---:|---:|---:|
| `heavy css+dom (compat)` (200 rules, 400+ nodes) | 9.71 ms | **5.00 ms** (min 4.75 ms) | **1.94×** |
| `heavy css+dom (privacy)` | 6.03 ms | **5.36 ms** (min 4.96 ms) | **1.13×** |
| `screenshot 1280×720` | 16.88 ms | **14.50 ms** (min 13.82 ms) | **1.16×** |
| `jsdom 40 li (compat)` | 7.07 ms | **6.92 ms** (min 6.36 ms) | **1.02×** |
| `article 20KB md (compat)` | — | **4.20 ms** (min 4.04 ms) | lazy JS |
| `crawl 100p -j 1 (compat)` | — | **23.61 ms** (4,235 p/s) | matches privacy |
| `crawl 100p -j 4 (compat)` | 98.73 ms | **51.15 ms** | **1.93×** |
| `warm 100p md (compat)` (`--agent`) | — | **23.60 ms** (**4,237 p/s**) | — |
| `warm 100p md (privacy)` (`--agent`) | — | **25.28 ms** (**3,955 p/s**) | — |

### Reference vs Blood Browser v0.1.7

Historical baseline recorded in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) alongside current `e1a8ffe` numbers:

| Metric | Blood Browser v0.1.7 | `bareweb` (`e1a8ffe`) | Comparison |
|---|---:|---:|---:|
| Stripped binary size | 27.46 MB | **2.96 MB** | **9.3× smaller** |
| 20 KB article → markdown | 5.18 ms | **4.20 ms** (compat) | **1.23× faster** |
| 1280×720 screenshot | 18.98 ms | **14.50 ms** | **1.31× faster** |
| 100-page crawl, `-j 1` | 80.00 ms | **23.61 ms** (compat) | **3.4× faster** |
| 100-page crawl, `-j 4` | 76.00 ms | **51.15 ms** (compat) | **1.49× faster** |
| JS DOM page (40 `<li>` + sum) | **5.90 ms** | 6.92 ms | parity + extra Web APIs |

> Full methodology, fixtures, binary size audit (`.text` ~2.06 MB, `.rodata` ~757 KB, `data`/other ~144 KB), and historical tables: [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

## Quick Start

Requires Rust stable (edition 2021) and system OpenSSL, zlib, and brotli development packages (`libssl-dev`, `zlib1g-dev`, `libbrotli-dev` on Debian/Ubuntu).

```bash
git clone https://github.com/chetanchet/bareweb.git
cd bareweb

# Default release build (2.96 MB, bitmap font, image placeholders)
cargo build --release
cargo test --workspace    # 177 passing tests

# Opt-in visual build: needs libfreetype-dev libfontconfig1-dev libpng-dev libjpeg-dev
cargo build --release --features visual
```

The compiled binary is `target/release/bareweb`.

### Interactive terminal & X11 GUI

```bash
bareweb https://example.org
bareweb file:///path/to/page.html
bareweb --gui https://example.org   # loads libX11.so.6 at runtime via dlopen
```

In a TTY, single-key navigation is active (`b` back, `r` reload, `l` list links, `t` toggle text/markdown/agent view, `i` info/stats, `j`/`k`/arrows/space/`u` scroll, `q` quit). Type `g`, `c`, `f`, `s`, `p`, or a digit for command mode (`g <url>`, `c <ref>` click, `f <ref> <value>` fill, `s <ref>` submit, `p <file.png>` screenshot).

### Profiles

```bash
# compat (default): sandboxed QuickJS-ng (lazy init), compatible UA, HTTP allowed
bareweb https://example.org
bareweb --profile compat https://example.org

# privacy: JS off, HTTPS-only (loopback HTTP allowed), trackers blocked, DNT/GPC
bareweb --profile privacy https://example.org
```

Explicit flags (`--js`, `--no-js`, `--allow-http`, `--https-only`, `--block`, `--no-block`) override the selected profile.

### Headless dump, crawl, and screenshots

```bash
bareweb --headless --dump markdown https://example.org
bareweb --headless --dump text https://example.org
bareweb --headless --dump json https://example.org
bareweb --headless --dump agent https://example.org --stats
bareweb --headless --dump links https://example.org

# Work-stealing multi-URL crawl (-j / --jobs, 1..=64)
bareweb --headless --dump markdown -j 4 https://example.org/a https://example.org/b

# Clean viewport screenshot (no URL/status chrome bar)
bareweb --headless --screenshot out.png --viewport 1280x720 https://example.org

# Include the top URL/TLS/blk chrome bar
bareweb --headless --chrome --screenshot out.png --viewport 1280x720 https://example.org
```

### Agent interfaces

```bash
bareweb --headless --agent                                   # persistent JSON-RPC over stdio
bareweb --headless --serve 127.0.0.1:8765 --token secret123  # loopback-only HTTP control API

curl -H "Authorization: Bearer secret123" \
  -d '{"id":1,"method":"navigate","params":{"url":"https://example.org"}}' \
  http://127.0.0.1:8765/rpc
```

## MCP Server (18 Tools)

`bareweb mcp` speaks newline-delimited JSON-RPC 2.0 over stdio (protocol version `2025-11-25`, also negotiating `2025-06-18`, `2025-03-26`, and `2024-11-05`). Diagnostics go to stderr so stdout stays pure JSON-RPC.

```bash
# Claude Code
claude mcp add bareweb -- /absolute/path/to/bareweb mcp

# Privacy-hardened MCP server
claude mcp add bareweb -- /absolute/path/to/bareweb mcp --profile privacy
```

Cursor (`.cursor/mcp.json`) or a project `.mcp.json`:

```json
{
  "mcpServers": {
    "bareweb": {
      "command": "/absolute/path/to/bareweb",
      "args": ["mcp"]
    }
  }
}
```

| Category | Tools |
|---|---|
| Navigation | `navigate`, `back`, `forward`, `reload` |
| Page content | `snapshot` (`json`, `agent`, `text`, `markdown`), `extract_links`, `extract_text` |
| Interaction | `click`, `fill`, `submit` |
| Rendering | `set_viewport`, `screenshot` (clean PNG viewport MCP image by default, or `.png`/`.ppm` file when `path` is set; `chrome: true` adds URL/TLS bar) |
| JavaScript | `eval`, `console`, `wait_timers` (on in `compat`; require `--js` in `--profile privacy`) |
| Session & privacy | `stats`, `cookies_clear`, `block_domain` |

## Security & Sandboxing

- **Sandboxed QuickJS-ng `v0.18.0`.** Vendored core only — no `quickjs-libc`, filesystem, or process access. Fresh realm per navigation, lazy initialization on script-free pages, **16 MiB** heap limit (`--js-mem`), and **2000 ms** per-turn timeout (`--js-timeout`).
- **Strict TLS 1.2+ with session resumption.** System OpenSSL verifies certificates, hostname, and SNI. Shared `SSL_CTX` and a 32-host `SSL_SESSION` cache avoid redundant handshakes.
- **Hardened loopback HTTP API (`--serve`).** Validates `Host` (DNS rebinding guard) and `Origin` (CSRF guard), rejects oversized request bodies with `413`, and checks Bearer tokens in constant time.
- **SSRF & redirect guards.** 10-hop redirect cap, cross-origin `Referer` suppression, and JS `fetch()` routed through `bareweb-net` with scheme and loopback enforcement.
- **In-memory only.** Cookies, Web Storage, history, and stylesheet caches vanish on exit. Third-party cookies are blocked in `privacy` mode; extend tracker blocking with `--blocklist <file>`.
- **Hard resource limits.** Response cap `--max-bytes` (default `8388608` bytes / 8 MiB, enforced *after* decompression) and network timeout `--timeout` (default `15` s).

<details>
<summary><b>All CLI flags</b></summary>

| Flag | Default | Description |
|---|---|---|
| `--profile privacy\|compat` | `compat` | Select compatibility/automation or privacy-first defaults |
| `--allow-http` | on in `compat` | Allow plain HTTP for non-localhost hosts |
| `--https-only` | on in `privacy` | Force HTTPS-only even in `--profile compat` |
| `--no-block` / `--block` | blocking on in `privacy` | Disable / re-enable tracker blocking |
| `--blocklist <file>` | none | Load additional hosts/domains to block |
| `--no-css` | off | Skip fetching external stylesheets |
| `--js` / `--no-js` | JS on in `compat` | Enable / disable sandboxed QuickJS-ng |
| `--chrome` | off | Include the URL/TLS/blk chrome bar in `--screenshot` output |
| `--js-mem <mb>` | `16` | QuickJS-ng heap limit in MB |
| `--js-timeout <ms>` | `2000` | QuickJS-ng per-turn timeout in ms |
| `--viewport <WxH>` | `1024x768` | Layout viewport dimensions |
| `-j, --jobs <N>` | `1` | Parallel workers for multi-URL `--dump` (1..=64) |
| `--timeout <secs>` | `15` | Network timeout in seconds |
| `--max-bytes <n>` | `8388608` | Maximum response body size in bytes (post-decompression) |
| `--stats` | off | Print security/privacy and RSS memory stats to stderr |
| `-h, --help` / `-V, --version` | — | Show help or version |

</details>

## Architecture

<p align="center">
  <img src="docs/assets/architecture.png" alt="bareweb six-crate architecture diagram" width="100%" />
</p>

| Crate | Tests | Purpose | External deps |
|---|---:|---|---|
| `bareweb-cli` | 24 | `bareweb` binary: arg parser, TUI, optional X11 GUI, work-stealing `--dump`, `--screenshot`, `--agent`, `--serve`, `bareweb mcp` | None (`std` only) |
| `bareweb-agent` | 26 | Hand-written JSON (`std::fmt::Write`), stateful `BrowserSession`, zero-clone history, `SharedStylesheetCache`, loopback HTTP API, 18-tool MCP server | None (`std` only) |
| `bareweb-net` | 25 | HTTP/1.1 multi-host pool (16), strict TLS 1.2+ with shared `SSL_CTX` & `SSL_SESSION` resumption (32), stack-buffered gzip/deflate/brotli, `HashSet` tracker blocker, cookies | `std` + system `libssl`, `libcrypto`, `libz`, `libbrotlidec` |
| `bareweb-dom` | 32 | Arena DOM, `tag_mask` bitmask, O(1) `id_index`, boxed `ComputedStyle`, indexed `CompiledStylesheet` (`u32` buckets), incremental dirty-subtree restyle, zero-clone Markdown/snapshot | None (`std` only) |
| `bareweb-layout` | 45 | Block/inline/Flex/Grid/table/float/positioned layout, aligned `u32` fills, branchless PNG Sub filter peel, `Arc<[u8]>` bitmaps, inline SVG, optional `--features visual` | None (`std` only; `visual` links system libs) |
| `bareweb-js` | 25 | Sandboxed QuickJS-ng `v0.18.0`, precompiled `bootstrap.bc`, lazy init/cascade, ES modules, open Shadow DOM, `bareweb-net`-routed `fetch()` | `std` + vendored MIT C core |

## Rendering Limitations

bareweb uses a compact software renderer designed for layout debugging, fast snapshots, and agent inspection rather than Chrome/WPT parity.

**Supported today**
- Block, inline, list-item, CSS Flexbox, CSS Grid (`fr`, `repeat`, `minmax`, `gap`, `grid-column`), and CSS tables (`colspan`/`rowspan`, HTML table attributes).
- Multi-float `FloatBox` band wrapping, `clear: left | right | both`, and overflow/scrolling containers (`overflow` / `overflow-x` / `overflow-y`: `visible | hidden | clip | scroll | auto`) with command/hit clipping and rendered scrollbar tracks/thumbs.
- `position: relative/absolute/fixed/sticky`, stacking order with negative `z-index` layers painted behind in-flow content, `isolation: isolate`, `box-sizing`, `border-radius`, `opacity`, and inline `<svg>` (`viewBox`, shapes, `M/L/H/V/Z` paths).
- Real `<canvas>` 2D software rendering (`fillRect`, `clearRect`, `strokeRect`, paths, `arc`, `fill`, `stroke`, `save`/`restore`, transforms, `getImageData`/`putImageData`, `toDataURL('image/png')`) synced into screenshots.
- Advanced CSS selectors: `:has()`, `:is()`, `:where()`, `:not()`, `:empty`, `:checked`, `:disabled`, `:enabled`, `:first-of-type`, `:last-of-type`, `:only-of-type`, `:nth-of-type()`, `:nth-last-of-type()`, and `[attr|=val]`.
- `@font-face` parsing and bounded, privacy-aware TTF/OTF web font fetching into FreeType memory faces under `--features visual`.
- Default build uses an 8×16 bitmap font and compact image placeholders. `--features visual` adds FreeType/Fontconfig fonts and PNG/JPEG decoding (plus WebP when `libwebp` is installed).
- `--gui` loads `libX11.so.6` at runtime with Back/Forward, URL bar, loading indicator, wheel scrolling, and text editing.

**Intentionally out of scope / not implemented yet**
- WebGL and WebGPU (GPU shader pipelines are outside the scope of a zero-crates.io-dependency CPU software engine).
- Full Web Platform Tests / Chrome parity (complete stacking-context compositing layers, font-selection matching across arbitrary fallback lists, downloaded WOFF2 fonts, and full float/inline wrapping edge cases).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option (`MIT OR Apache-2.0`).
