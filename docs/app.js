(() => {
  "use strict";

  const BENCH_DATA = {
    opt: {
      caption:
        "Comparing baseline commit bbc7a44 vs e1a8ffe (same VM & fixtures, stripped release build, 1 warmup + 5-run median).",
      rows: [
        {
          title: "Heavy CSS + DOM (compat)",
          delta: "1.94× faster",
          items: [
            { label: "After PRs #16–#18", value: "5.00 ms", pct: 51.5, cls: "is-now" },
            { label: "Baseline (bbc7a44)", value: "9.71 ms", pct: 100, cls: "is-old" }
          ]
        },
        {
          title: "100-page crawl -j 4 (compat)",
          delta: "1.93× faster",
          items: [
            { label: "After PRs #16–#18", value: "51.15 ms", pct: 51.8, cls: "is-now" },
            { label: "Baseline (bbc7a44)", value: "98.73 ms", pct: 100, cls: "is-old" }
          ]
        },
        {
          title: "1280×720 screenshot",
          delta: "1.16× faster",
          items: [
            { label: "After PRs #16–#18", value: "14.50 ms", pct: 85.9, cls: "is-now" },
            { label: "Baseline (bbc7a44)", value: "16.88 ms", pct: 100, cls: "is-old" }
          ]
        },
        {
          title: "Heavy CSS + DOM (privacy)",
          delta: "1.13× faster",
          items: [
            { label: "After PRs #16–#18", value: "5.36 ms", pct: 88.9, cls: "is-now" },
            { label: "Baseline (bbc7a44)", value: "6.03 ms", pct: 100, cls: "is-old" }
          ]
        },
        {
          title: "Warm 100-page crawl (--agent)",
          delta: "4,237 pages/s",
          items: [
            { label: "compat (lazy JS)", value: "23.60 ms", pct: 93.4, cls: "is-now" },
            { label: "privacy", value: "25.28 ms", pct: 100, cls: "is-old" }
          ]
        },
        {
          title: "20 KB article → markdown (compat)",
          delta: "lazy JS",
          items: [
            { label: "compat (e1a8ffe)", value: "4.20 ms", pct: 93.1, cls: "is-now" },
            { label: "privacy (e1a8ffe)", value: "4.51 ms", pct: 100, cls: "is-old" }
          ]
        }
      ]
    },
    bb: {
      caption:
        "Historical Blood Browser v0.1.7 baseline from docs/BENCHMARKS.md vs current bareweb release build (e1a8ffe).",
      rows: [
        {
          title: "Stripped release binary",
          delta: "9.3× smaller",
          items: [
            { label: "bareweb (e1a8ffe)", value: "2.96 MB", pct: 10.8, cls: "is-now" },
            { label: "Blood Browser v0.1.7", value: "27.46 MB", pct: 100, cls: "is-bb" }
          ]
        },
        {
          title: "100-page crawl -j 1",
          delta: "3.4× faster",
          items: [
            { label: "bareweb compat (e1a8ffe)", value: "23.61 ms", pct: 29.5, cls: "is-now" },
            { label: "Blood Browser v0.1.7", value: "80.00 ms", pct: 100, cls: "is-bb" }
          ]
        },
        {
          title: "1280×720 screenshot",
          delta: "1.31× faster",
          items: [
            { label: "bareweb (e1a8ffe)", value: "14.50 ms", pct: 76.4, cls: "is-now" },
            { label: "Blood Browser v0.1.7", value: "18.98 ms", pct: 100, cls: "is-bb" }
          ]
        },
        {
          title: "20 KB article → markdown",
          delta: "1.23× faster",
          items: [
            { label: "bareweb compat (e1a8ffe)", value: "4.20 ms", pct: 81.1, cls: "is-now" },
            { label: "Blood Browser v0.1.7", value: "5.18 ms", pct: 100, cls: "is-bb" }
          ]
        },
        {
          title: "100-page crawl -j 4",
          delta: "1.49× faster",
          items: [
            { label: "bareweb compat (e1a8ffe)", value: "51.15 ms", pct: 67.3, cls: "is-now" },
            { label: "Blood Browser v0.1.7", value: "76.00 ms", pct: 100, cls: "is-bb" }
          ]
        },
        {
          title: "JS DOM page (40 li + sum)",
          delta: "parity + extra APIs",
          items: [
            { label: "Blood Browser v0.1.7", value: "5.90 ms", pct: 85.3, cls: "is-bb" },
            { label: "bareweb compat (e1a8ffe)", value: "6.92 ms", pct: 100, cls: "is-now" }
          ]
        }
      ]
    }
  };

  const CRATES = {
    cli: {
      name: "bareweb-cli",
      tests: "24 tests (21 unit · 2 mcp · 1 screenshot)",
      summary:
        "Binary entry point with a hand-written argument parser, interactive TTY terminal browser, optional runtime-loaded X11 GUI (--gui), and headless automation modes.",
      highlights: [
        "AtomicUsize work-stealing batch crawler for multi-URL --dump (-j 1..=64)",
        "navigate_no_snapshot() fast path for --screenshot runs",
        "Single-key TUI navigation and command line (g, c, f, s, p)",
        "Dispatches --agent (stdio JSON-RPC), --serve (loopback HTTP), and bareweb mcp"
      ],
      deps: "None (std only; optional runtime dlopen of libX11.so.6 for --gui)"
    },
    agent: {
      name: "bareweb-agent",
      tests: "26 tests",
      summary:
        "Stateful BrowserSession engine, hand-written JSON parser/serializer (std::fmt::Write), loopback HTTP control API, and built-in 18-tool MCP server.",
      highlights: [
        "Lazy JsRuntime initialization and zero-clone history/snapshot handling",
        "Bounded SharedStylesheetCache storing Arc<CompiledStylesheet>",
        "Host/Origin validation and constant-time Bearer token auth on --serve",
        "Parallel external stylesheet fetching (up to 4 workers) with PrivacyStats::merge"
      ],
      deps: "None (std only)"
    },
    net: {
      name: "bareweb-net",
      tests: "25 tests",
      summary:
        "HTTP/1.1 keep-alive and HTTPS client with strict OpenSSL verification, gzip/deflate/brotli decoding, tracker blocking, and in-memory cookie jar.",
      highlights: [
        "Shared SSL_CTX + 32-host SSL_SESSION TLS resumption cache",
        "Bounded multi-host HTTP/1.1 keep-alive pool (MAX_POOLED_CONNS = 16) + shared DNS cache",
        "Reusable request buffer and stack-buffered stream decompression",
        "OnceLock<HashSet> suffix-walking tracker blocker, redirect cap (10), and SSRF guards"
      ],
      deps: "std + system libssl, libcrypto, libz, libbrotlidec"
    },
    dom: {
      name: "bareweb-dom",
      tests: "32 tests",
      summary:
        "Arena-allocated DOM, HTML5-aware tokenizer/parser, indexed CSS parser and cascade, selector engine, and zero-clone Markdown/agent snapshot extractors.",
      highlights: [
        "Boxed ComputedStyle inside NodeKind::Element + Document::with_capacity",
        "u64 tag_mask presence bitmask and O(1) id_index lookup",
        "CompiledStylesheet indexed by rightmost selector with u32 buckets",
        "Cow<str> comment stripping, eq_ignore_ascii_case matching, and dirty-subtree restyle"
      ],
      deps: "None (std only)"
    },
    layout: {
      name: "bareweb-layout",
      tests: "45 tests",
      summary:
        "Block, inline, Flexbox, CSS Grid, table, float, and positioned layout engine paired with a software framebuffer, inline SVG rasterizer, and zlib PNG encoder.",
      highlights: [
        "Aligned u32 slice fills in fill_rect and branchless PNG Sub filter peel",
        "Reusable zero-fill-free PNG/zlib compression scratch buffers",
        "Arc<[u8]> image bitmaps with copy-on-write only for non-1.0 opacity",
        "Optional --features visual adds FreeType/Fontconfig fonts and PNG/JPEG/WebP decoding"
      ],
      deps: "None (std only); --features visual links FreeType, Fontconfig, libpng, libjpeg, optional libwebp"
    },
    js: {
      name: "bareweb-js",
      tests: "25 tests",
      summary:
        "Sandboxed QuickJS-ng v0.18.0 runtime bridged to bareweb-dom and bareweb-net with timers, ES modules, open Shadow DOM, and in-memory Web Storage.",
      highlights: [
        "Precompiled bootstrap.bc bytecode loaded via JS_ReadObject on realm reset",
        "Lazy realm creation/reset — script-free pages pay zero JS startup cost",
        "On-demand CSS cascade on getComputedStyle() calls",
        "16 MiB heap cap, 2000 ms timeout, no quickjs-libc, scheme/loopback fetch guards"
      ],
      deps: "std + vendored MIT-licensed QuickJS-ng v0.18.0 C core"
    }
  };

  const MCP_TOOLS = [
    { name: "navigate", category: "Navigation", desc: "Load a URL in the active session (HTTP/HTTPS, file://, or data:)." },
    { name: "back", category: "Navigation", desc: "Move backward in the in-memory zero-clone session history stack." },
    { name: "forward", category: "Navigation", desc: "Move forward in session history." },
    { name: "reload", category: "Navigation", desc: "Refetch and re-parse the current page URL." },
    { name: "snapshot", category: "Content", desc: "Return structured page content as json, agent, text, or markdown." },
    { name: "extract_links", category: "Content", desc: "List resolved links with reference indices and anchor text." },
    { name: "extract_text", category: "Content", desc: "Extract readable plain text from the rendered document." },
    { name: "click", category: "Interaction", desc: "Activate a link or button by element reference from the snapshot." },
    { name: "fill", category: "Interaction", desc: "Set the value of an input, textarea, or select control by ref." },
    { name: "submit", category: "Interaction", desc: "Submit a form by ref using bareweb-net with current cookies." },
    { name: "set_viewport", category: "Rendering", desc: "Update the layout viewport dimensions (WxH) for subsequent renders." },
    { name: "screenshot", category: "Rendering", desc: "Return a clean PNG viewport image (or write .png/.ppm if path is set); chrome: true adds the URL/TLS bar." },
    { name: "eval", category: "JavaScript", desc: "Evaluate JS inside sandboxed QuickJS-ng (default in compat; pass --js in privacy)." },
    { name: "console", category: "JavaScript", desc: "Read captured console log/warn/error output from the active realm." },
    { name: "wait_timers", category: "JavaScript", desc: "Advance and flush pending setTimeout/microtask timers up to timeout." },
    { name: "stats", category: "Session", desc: "Report blocked requests, stripped params, TLS info, and connection stats." },
    { name: "cookies_clear", category: "Session", desc: "Clear all in-memory cookies for the active session." },
    { name: "block_domain", category: "Session", desc: "Add a hostname/domain to the session's runtime tracker blocklist." }
  ];

  // Mobile nav toggle
  const navToggle = document.getElementById("nav-toggle");
  const primaryNav = document.getElementById("primary-nav");
  if (navToggle && primaryNav) {
    navToggle.addEventListener("click", () => {
      const open = primaryNav.classList.toggle("is-open");
      navToggle.setAttribute("aria-expanded", String(open));
    });
    primaryNav.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", () => {
        primaryNav.classList.remove("is-open");
        navToggle.setAttribute("aria-expanded", "false");
      });
    });
  }

  // Copy helper
  function copyText(text, btn) {
    const original = btn.textContent;
    const markCopied = () => {
      btn.textContent = "Copied";
      btn.classList.add("is-copied");
      window.setTimeout(() => {
        btn.textContent = original;
        btn.classList.remove("is-copied");
      }, 1500);
    };

    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(markCopied).catch(() => fallbackCopy(text, markCopied));
    } else {
      fallbackCopy(text, markCopied);
    }
  }

  function fallbackCopy(text, done) {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand("copy");
      done();
    } catch (_err) {
      // ignore
    }
    ta.remove();
  }

  document.querySelectorAll("[data-copy-target]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = document.getElementById(btn.getAttribute("data-copy-target"));
      if (target) {
        copyText(target.textContent.trim(), btn);
      }
    });
  });

  // Hero terminal tabs
  const termTabs = document.querySelectorAll("[data-term-tab]");
  const termPanels = document.querySelectorAll(".term-panel");
  const termCopyBtn = document.getElementById("term-copy-btn");

  termTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const key = tab.getAttribute("data-term-tab");
      termTabs.forEach((t) => {
        const active = t === tab;
        t.classList.toggle("is-active", active);
        t.setAttribute("aria-selected", String(active));
      });
      termPanels.forEach((panel) => {
        const active = panel.id === `panel-${key}`;
        panel.classList.toggle("is-active", active);
        panel.hidden = !active;
      });
    });
  });

  if (termCopyBtn) {
    termCopyBtn.addEventListener("click", () => {
      const activePanel = document.querySelector(".term-panel.is-active");
      if (activePanel) {
        copyText(activePanel.textContent.trim(), termCopyBtn);
      }
    });
  }

  // Benchmarks renderer
  const benchStage = document.getElementById("bench-stage");
  const benchCaption = document.getElementById("bench-caption");
  const benchBtns = document.querySelectorAll("[data-bench-mode]");

  function renderBench(mode) {
    const data = BENCH_DATA[mode];
    if (!data || !benchStage) return;

    benchStage.innerHTML = data.rows
      .map(
        (row) => `
        <article class="bench-row">
          <div class="bench-row-head">
            <h3>${row.title}</h3>
            <span class="bench-delta">${row.delta}</span>
          </div>
          ${row.items
            .map(
              (it) => `
              <div class="bar-item">
                <div class="bar-meta">
                  <span>${it.label}</span>
                  <span class="val mono">${it.value}</span>
                </div>
                <div class="bar-track">
                  <div class="bar-fill ${it.cls}" data-target-width="${it.pct}%"></div>
                </div>
              </div>`
            )
            .join("")}
        </article>`
      )
      .join("");

    if (benchCaption) {
      benchCaption.textContent = data.caption;
    }

    requestAnimationFrame(() => {
      benchStage.querySelectorAll(".bar-fill").forEach((el) => {
        el.style.width = el.getAttribute("data-target-width");
      });
    });
  }

  benchBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.getAttribute("data-bench-mode");
      benchBtns.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", String(active));
      });
      renderBench(mode);
    });
  });

  renderBench("opt");

  // Architecture crate inspector
  const crateNodes = document.querySelectorAll("[data-crate]");
  const crateDetail = document.getElementById("crate-detail");

  function renderCrate(key) {
    const c = CRATES[key];
    if (!c || !crateDetail) return;

    crateDetail.innerHTML = `
      <div class="crate-detail-head">
        <h3 class="mono">${c.name}</h3>
        <span class="crate-tests mono">${c.tests}</span>
      </div>
      <p>${c.summary}</p>
      <h4>Key engineering highlights</h4>
      <ul>
        ${c.highlights.map((h) => `<li>${h}</li>`).join("")}
      </ul>
      <div class="crate-deps"><strong>External deps:</strong> ${c.deps}</div>
    `;
  }

  crateNodes.forEach((node) => {
    node.addEventListener("click", () => {
      const key = node.getAttribute("data-crate");
      crateNodes.forEach((n) => {
        const active = n === node;
        n.classList.toggle("is-active", active);
        n.setAttribute("aria-selected", String(active));
      });
      renderCrate(key);
    });
  });

  renderCrate("cli");

  // Interactive Profile / CLI / MCP config builder
  const cfg = {
    profile: "compat",
    js: "default",
    transport: "default",
    trackers: "default",
    viewport: "1280x720",
    chrome: false
  };

  const outCli = document.getElementById("out-cli");
  const outClaude = document.getElementById("out-claude");
  const outCursor = document.getElementById("out-cursor");
  const cfgChrome = document.getElementById("cfg-chrome");

  function updateBuilder() {
    const mcpArgs = ["mcp"];
    if (cfg.profile === "privacy") mcpArgs.push("--profile", "privacy");
    if (cfg.js !== "default") mcpArgs.push(cfg.js);
    if (cfg.transport !== "default") mcpArgs.push(cfg.transport);
    if (cfg.trackers !== "default") mcpArgs.push(cfg.trackers);
    if (cfg.chrome) mcpArgs.push("--chrome");
    if (cfg.viewport !== "1024x768") mcpArgs.push("--viewport", cfg.viewport);

    const cliParts = ["bareweb", "--headless"];
    if (cfg.profile === "privacy") cliParts.push("--profile", "privacy");
    if (cfg.js !== "default") cliParts.push(cfg.js);
    if (cfg.transport !== "default") cliParts.push(cfg.transport);
    if (cfg.trackers !== "default") cliParts.push(cfg.trackers);
    if (cfg.chrome) cliParts.push("--chrome");
    cliParts.push("--screenshot", "out.png", "--viewport", cfg.viewport, "https://example.org");

    if (outCli) {
      outCli.textContent = cliParts.join(" ");
    }
    if (outClaude) {
      outClaude.textContent = `claude mcp add bareweb -- /abs/path/to/bareweb ${mcpArgs.join(" ")}`;
    }
    if (outCursor) {
      outCursor.textContent = JSON.stringify(
        {
          mcpServers: {
            bareweb: {
              command: "/abs/path/to/bareweb",
              args: mcpArgs
            }
          }
        },
        null,
        2
      );
    }
  }

  document.querySelectorAll("[data-cfg-group]").forEach((group) => {
    const key = group.getAttribute("data-cfg-group");
    group.querySelectorAll(".chip").forEach((chip) => {
      chip.addEventListener("click", () => {
        cfg[key] = chip.getAttribute("data-val");
        group.querySelectorAll(".chip").forEach((c) => {
          c.classList.toggle("is-active", c === chip);
        });
        updateBuilder();
      });
    });
  });

  if (cfgChrome) {
    cfgChrome.addEventListener("change", () => {
      cfg.chrome = cfgChrome.checked;
      updateBuilder();
    });
  }

  updateBuilder();

  // Filterable MCP tools table
  const mcpBody = document.getElementById("mcp-tools-body");
  const filterBtns = document.querySelectorAll("[data-mcp-filter]");

  function renderMcpTools(category) {
    if (!mcpBody) return;
    const filtered =
      category === "all" ? MCP_TOOLS : MCP_TOOLS.filter((t) => t.category === category);
    mcpBody.innerHTML = filtered
      .map(
        (tool) => `
        <tr>
          <td>${tool.name}</td>
          <td><span class="cat-label">${tool.category}</span></td>
          <td>${tool.desc}</td>
        </tr>`
      )
      .join("");
  }

  filterBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const cat = btn.getAttribute("data-mcp-filter");
      filterBtns.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", String(active));
      });
      renderMcpTools(cat);
    });
  });

  renderMcpTools("all");
})();
