use std::ffi::{CStr, CString};
use std::os::raw::c_void;
use std::time::{Duration, Instant};

use bareweb_dom::{Document, NodeId, NodeKind};
use bareweb_net::{HttpClient, NetError};

use crate::ffi::{
    bw_call, bw_eval, bw_eval_compiled, bw_eval_flag_global, bw_free_context, bw_free_runtime,
    bw_free_value, bw_get_global_object, bw_get_property_str, bw_is_exception, bw_is_job_pending,
    bw_execute_pending_job, bw_memory_used_bytes, bw_new_bool, bw_new_context, bw_new_int32,
    bw_new_runtime, bw_set_interrupt_handler, bw_set_max_stack_size, bw_set_memory_limit,
    bw_set_runtime_opaque, bw_to_bool, bw_undefined, js_str, js_to_string_lossy,
    take_exception_string, JsContextRaw, JsRuntimeRaw, JsVal,
};
use crate::host::{
    build_host_object, interrupt_handler, origin_of, resolve_against_base, HostGuard, HostState,
    RuntimeState, StorageStore, TimerEntry,
};
use crate::{JsConfig, JsError, JsStats};

const BOOTSTRAP_JS: &str = include_str!("bootstrap.js");
const BOOTSTRAP_BC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bootstrap.bc"));

pub struct JsRuntime {
    config: JsConfig,
    rt: *mut JsRuntimeRaw,
    ctx: *mut JsContextRaw,
    rt_state: Box<RuntimeState>,
    dispatch_fn: JsVal,
    invoke_timer_fn: JsVal,
    timers: Vec<TimerEntry>,
    next_timer_id: u32,
    console: Vec<String>,
    local_storage: StorageStore,
    session_storage: StorageStore,
    stats: JsStats,
    ready_state: String,
}

impl JsRuntime {
    pub fn new(config: JsConfig) -> Result<Self, JsError> {
        unsafe {
            let rt = bw_new_runtime();
            if rt.is_null() {
                return Err(JsError::InitFailed("JS_NewRuntime returned null".into()));
            }
            bw_set_memory_limit(rt, config.memory_limit_bytes);
            bw_set_max_stack_size(rt, config.stack_limit_bytes);

            let mut rt_state = Box::new(RuntimeState {
                deadline: Instant::now() + Duration::from_millis(config.timeout_ms.max(1)),
                timed_out: false,
            });
            let state_ptr = (&mut *rt_state as *mut RuntimeState).cast::<c_void>();
            bw_set_runtime_opaque(rt, state_ptr);
            bw_set_interrupt_handler(rt, Some(interrupt_handler), state_ptr);

            let mut runtime = Self {
                config,
                rt,
                ctx: std::ptr::null_mut(),
                rt_state,
                dispatch_fn: bw_undefined(),
                invoke_timer_fn: bw_undefined(),
                timers: Vec::new(),
                next_timer_id: 1,
                console: Vec::new(),
                local_storage: StorageStore::default(),
                session_storage: StorageStore::default(),
                stats: JsStats::default(),
                ready_state: "loading".to_string(),
            };
            runtime.init_context()?;
            Ok(runtime)
        }
    }

    /// Creates a fresh clean JS realm (used on navigation so pages cannot leak globals/listeners).
    pub fn reset(&mut self) -> Result<(), JsError> {
        unsafe {
            self.free_context();
        }
        self.timers.clear();
        self.next_timer_id = 1;
        self.session_storage.clear_all();
        self.stats = JsStats::default();
        self.ready_state = "loading".to_string();
        self.init_context()
    }

    fn init_context(&mut self) -> Result<(), JsError> {
        unsafe {
            let ctx = bw_new_context(self.rt);
            if ctx.is_null() {
                return Err(JsError::InitFailed("JS_NewContext returned null".into()));
            }
            self.ctx = ctx;
            self.reset_deadline();

            let mut factory = bw_eval_compiled(ctx, BOOTSTRAP_BC.as_ptr(), BOOTSTRAP_BC.len());
            if bw_is_exception(factory) != 0 {
                let _ = take_exception_string(ctx);
                let fname = CStr::from_bytes_with_nul_unchecked(b"bareweb:bootstrap\0");
                factory = bw_eval(
                    ctx,
                    BOOTSTRAP_JS.as_ptr().cast(),
                    BOOTSTRAP_JS.len(),
                    fname.as_ptr(),
                    bw_eval_flag_global(),
                );
            }
            if bw_is_exception(factory) != 0 {
                let err = self.classify_exception(ctx);
                self.free_context();
                return Err(err);
            }

            let host_obj = build_host_object(ctx);
            let global = bw_get_global_object(ctx);
            let args = [host_obj];
            let api = bw_call(ctx, factory, global, 1, args.as_ptr());
            bw_free_value(ctx, host_obj);
            bw_free_value(ctx, factory);
            bw_free_value(ctx, global);

            if bw_is_exception(api) != 0 {
                let err = self.classify_exception(ctx);
                self.free_context();
                return Err(err);
            }

            let dispatch_key = CStr::from_bytes_with_nul_unchecked(b"dispatchEvent\0");
            let timer_key = CStr::from_bytes_with_nul_unchecked(b"invokeTimer\0");
            self.dispatch_fn = bw_get_property_str(ctx, api, dispatch_key.as_ptr());
            self.invoke_timer_fn = bw_get_property_str(ctx, api, timer_key.as_ptr());
            bw_free_value(ctx, api);

            Ok(())
        }
    }

    unsafe fn free_context(&mut self) {
        if !self.ctx.is_null() {
            bw_free_value(self.ctx, self.dispatch_fn);
            bw_free_value(self.ctx, self.invoke_timer_fn);
            self.dispatch_fn = bw_undefined();
            self.invoke_timer_fn = bw_undefined();
            bw_free_context(self.ctx);
            self.ctx = std::ptr::null_mut();
        }
    }

    fn reset_deadline(&mut self) {
        self.rt_state.timed_out = false;
        self.rt_state.deadline =
            Instant::now() + Duration::from_millis(self.config.timeout_ms.max(1));
    }

    unsafe fn classify_exception(&mut self, ctx: *mut JsContextRaw) -> JsError {
        if self.rt_state.timed_out {
            // Clear pending exception so runtime remains usable for subsequent calls.
            let _ = take_exception_string(ctx);
            self.rt_state.timed_out = false;
            return JsError::Timeout;
        }
        let msg = take_exception_string(ctx);
        let lower = msg.to_ascii_lowercase();
        if lower.contains("out of memory") {
            JsError::MemoryLimit
        } else {
            JsError::SyntaxOrRuntime(msg)
        }
    }

    unsafe fn make_host_guard(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
    ) -> HostGuard {
        let origin = origin_of(base_url);
        HostGuard::new(
            self.ctx,
            HostState {
                doc: doc as *mut Document,
                client: client as *mut HttpClient,
                base_url: base_url.to_string(),
                origin,
                ready_state: self.ready_state.clone(),
                stats: &mut self.stats as *mut JsStats,
                timers: &mut self.timers as *mut Vec<TimerEntry>,
                next_timer_id: &mut self.next_timer_id as *mut u32,
                console: &mut self.console as *mut Vec<String>,
                local_storage: &mut self.local_storage as *mut StorageStore,
                session_storage: &mut self.session_storage as *mut StorageStore,
                max_timers: self.config.max_timers,
                max_console_entries: self.config.max_console_entries,
            },
        )
    }

    unsafe fn drain_microtasks(&mut self) -> Result<(), JsError> {
        let mut job_ctx: *mut JsContextRaw = std::ptr::null_mut();
        while bw_is_job_pending(self.rt) != 0 {
            if Instant::now() >= self.rt_state.deadline {
                self.rt_state.timed_out = true;
                return Err(JsError::Timeout);
            }
            let rc = bw_execute_pending_job(self.rt, &mut job_ctx);
            if rc < 0 {
                let err_ctx = if job_ctx.is_null() {
                    self.ctx
                } else {
                    job_ctx
                };
                return Err(self.classify_exception(err_ctx));
            }
        }
        Ok(())
    }

    unsafe fn eval_inner(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        code: &str,
        filename: &str,
    ) -> Result<String, JsError> {
        if code.len() > self.config.max_script_bytes {
            return Err(JsError::ScriptBlocked(format!(
                "script exceeded max size ({} > {} bytes)",
                code.len(),
                self.config.max_script_bytes
            )));
        }
        self.reset_deadline();
        let _guard = self.make_host_guard(doc, client, base_url);
        let c_file = CString::new(filename).unwrap_or_else(|_| CString::new("<script>").unwrap());
        let val = bw_eval(
            self.ctx,
            code.as_ptr().cast(),
            code.len(),
            c_file.as_ptr(),
            bw_eval_flag_global(),
        );
        if bw_is_exception(val) != 0 {
            return Err(self.classify_exception(self.ctx));
        }
        let result_str = js_to_string_lossy(self.ctx, val);
        bw_free_value(self.ctx, val);
        if let Err(err) = self.drain_microtasks() {
            return Err(err);
        }
        Ok(result_str)
    }

    /// Evaluates arbitrary JS code in the current page realm and returns the stringified result.
    pub fn eval(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        code: &str,
    ) -> Result<String, JsError> {
        let res = unsafe { self.eval_inner(doc, client, base_url, code, "<eval>") };
        self.stats.memory_used_bytes = self.memory_used_bytes();
        if let Err(ref e) = res {
            self.stats.last_error = Some(e.to_string());
        }
        res
    }

    /// Executes inline and external `<script>` elements in document order, respecting `defer`
    /// and enforcing `bareweb-net` privacy/blocklist checks on external scripts.
    pub fn execute_page_scripts(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
    ) -> JsStats {
        let scripts = doc.find_all_by_tag("script");
        let mut normal: Vec<(Option<String>, String)> = Vec::new();
        let mut deferred: Vec<(Option<String>, String)> = Vec::new();

        for sid in scripts {
            let Some(node) = doc.get(sid) else {
                continue;
            };
            let type_attr = node.attr("type").unwrap_or("").trim();
            if !is_executable_script_type(type_attr) {
                continue;
            }
            let is_defer = node.has_attr("defer");
            let src_attr = node.attr("src").map(|s| s.trim().to_string());
            let mut inline_code = String::new();
            if src_attr.as_deref().unwrap_or("").is_empty() {
                for &cid in &node.children {
                    if let Some(NodeKind::Text(t)) = doc.get(cid).map(|n| &n.kind) {
                        inline_code.push_str(t);
                    }
                }
            }
            let entry = (
                src_attr.filter(|s| !s.is_empty()),
                inline_code,
            );
            if is_defer && entry.0.is_some() {
                deferred.push(entry);
            } else {
                normal.push(entry);
            }
        }

        let all_scripts = normal.into_iter().chain(deferred);
        for (idx, (src, inline)) in all_scripts.enumerate() {
            if self.stats.scripts_run >= self.config.max_scripts {
                self.stats.scripts_blocked += 1;
                self.stats.last_error = Some(format!(
                    "script limit reached (max {})",
                    self.config.max_scripts
                ));
                break;
            }

            let (code, label) = match src {
                Some(ref raw_src) => {
                    let resolved = resolve_against_base(base_url, raw_src);
                    let referer = if base_url.is_empty() {
                        None
                    } else {
                        Some(base_url)
                    };
                    match client.fetch_subresource(&resolved, referer) {
                        Ok(resp) => {
                            if resp.body.len() > self.config.max_script_bytes {
                                self.stats.scripts_blocked += 1;
                                self.stats.last_error = Some(format!(
                                    "script too large: {} ({} bytes)",
                                    resolved,
                                    resp.body.len()
                                ));
                                continue;
                            }
                            (resp.text(), resolved)
                        }
                        Err(NetError::Blocked(msg)) => {
                            self.stats.scripts_blocked += 1;
                            self.stats.last_error = Some(format!("blocked script: {}", msg));
                            continue;
                        }
                        Err(err) => {
                            self.stats.scripts_failed += 1;
                            self.stats.last_error =
                                Some(format!("failed script '{}': {}", resolved, err));
                            continue;
                        }
                    }
                }
                None => (inline, format!("<inline-script-{}>", idx)),
            };

            if code.trim().is_empty() {
                continue;
            }

            self.stats.scripts_run += 1;
            if let Err(err) = unsafe { self.eval_inner(doc, client, base_url, &code, &label) } {
                self.stats.scripts_failed += 1;
                self.stats.last_error = Some(err.to_string());
            }
        }

        // Fire DOMContentLoaded on document (bubbles to window)
        self.ready_state = "interactive".to_string();
        let _ = self.dispatch_event_key(doc, client, base_url, 0, "DOMContentLoaded", true, false);

        // Fire load on window
        self.ready_state = "complete".to_string();
        let _ = self.dispatch_event_key(doc, client, base_url, -1, "load", false, false);

        self.stats.memory_used_bytes = self.memory_used_bytes();
        self.stats.clone()
    }

    /// Dispatches a bubbling, cancelable `click` event on `node_id`.
    /// Returns `true` if `preventDefault()` was called.
    pub fn dispatch_click(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        node_id: NodeId,
    ) -> bool {
        let not_cancelled =
            self.dispatch_event_key(doc, client, base_url, node_id.0 as i32, "click", true, true);
        self.stats.memory_used_bytes = self.memory_used_bytes();
        !not_cancelled
    }

    /// Dispatches bubbling `input` and `change` events on `node_id`.
    pub fn dispatch_input(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        node_id: NodeId,
    ) {
        let _ =
            self.dispatch_event_key(doc, client, base_url, node_id.0 as i32, "input", true, false);
        let _ =
            self.dispatch_event_key(doc, client, base_url, node_id.0 as i32, "change", true, false);
        self.stats.memory_used_bytes = self.memory_used_bytes();
    }

    /// Dispatches a bubbling, cancelable `submit` event on `form_id`.
    /// Returns `true` if `preventDefault()` was called.
    pub fn dispatch_submit(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        form_id: NodeId,
    ) -> bool {
        let not_cancelled =
            self.dispatch_event_key(doc, client, base_url, form_id.0 as i32, "submit", true, true);
        self.stats.memory_used_bytes = self.memory_used_bytes();
        !not_cancelled
    }

    /// Returns `true` if the event was NOT cancelled (standard DOM `dispatchEvent` return value).
    fn dispatch_event_key(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        target_key: i32,
        event_type: &str,
        bubbles: bool,
        cancelable: bool,
    ) -> bool {
        self.stats.events_dispatched += 1;
        unsafe {
            self.reset_deadline();
            let _guard = self.make_host_guard(doc, client, base_url);
            let ev_type = js_str(self.ctx, event_type);
            let args = [
                bw_new_int32(self.ctx, target_key),
                ev_type,
                bw_new_bool(self.ctx, i32::from(bubbles)),
                bw_new_bool(self.ctx, i32::from(cancelable)),
            ];
            let res = bw_call(self.ctx, self.dispatch_fn, bw_undefined(), 4, args.as_ptr());
            bw_free_value(self.ctx, ev_type);

            if bw_is_exception(res) != 0 {
                let err = self.classify_exception(self.ctx);
                self.stats.last_error = Some(err.to_string());
                return true;
            }
            let not_cancelled = bw_to_bool(self.ctx, res) != 0;
            bw_free_value(self.ctx, res);
            if let Err(err) = self.drain_microtasks() {
                self.stats.last_error = Some(err.to_string());
            }
            not_cancelled
        }
    }

    /// Sleeps up to `max_wait_ms` if timers are pending and executes due callbacks in deadline order.
    /// Returns the number of timer callbacks fired.
    pub fn flush_timers(
        &mut self,
        doc: &mut Document,
        client: &mut HttpClient,
        base_url: &str,
        max_wait_ms: u64,
    ) -> usize {
        let end = Instant::now() + Duration::from_millis(max_wait_ms);
        let mut fired = 0usize;
        let max_firings = 256usize;

        while fired < max_firings {
            if self.timers.is_empty() {
                break;
            }
            let Some((next_idx, next_due)) = self
                .timers
                .iter()
                .enumerate()
                .min_by_key(|(_, t)| t.due)
                .map(|(i, t)| (i, t.due))
            else {
                break;
            };

            let now = Instant::now();
            if next_due > now {
                if next_due > end {
                    break;
                }
                let wait = next_due - now;
                std::thread::sleep(wait.min(Duration::from_millis(20)));
                continue;
            }

            let entry = self.timers.remove(next_idx);
            if let Some(interval) = entry.interval {
                self.timers.push(TimerEntry {
                    id: entry.id,
                    due: Instant::now() + interval,
                    interval: Some(interval),
                });
            }

            fired += 1;
            unsafe {
                self.reset_deadline();
                let _guard = self.make_host_guard(doc, client, base_url);
                let args = [bw_new_int32(self.ctx, entry.id as i32)];
                let res = bw_call(
                    self.ctx,
                    self.invoke_timer_fn,
                    bw_undefined(),
                    1,
                    args.as_ptr(),
                );
                if bw_is_exception(res) != 0 {
                    let err = self.classify_exception(self.ctx);
                    self.stats.last_error = Some(err.to_string());
                } else {
                    bw_free_value(self.ctx, res);
                    if let Err(err) = self.drain_microtasks() {
                        self.stats.last_error = Some(err.to_string());
                    }
                }
            }
        }

        self.stats.memory_used_bytes = self.memory_used_bytes();
        fired
    }

    pub fn console_logs(&self) -> &[String] {
        &self.console
    }

    pub fn clear_console(&mut self) {
        self.console.clear();
    }

    pub fn clear_storage(&mut self) {
        self.local_storage.clear_all();
        self.session_storage.clear_all();
    }

    pub fn stats(&self) -> JsStats {
        let mut s = self.stats.clone();
        s.memory_used_bytes = self.memory_used_bytes();
        s
    }

    pub fn has_pending_timers(&self) -> bool {
        !self.timers.is_empty()
    }

    fn memory_used_bytes(&self) -> usize {
        if self.rt.is_null() {
            0
        } else {
            unsafe { bw_memory_used_bytes(self.rt) }
        }
    }
}

impl Drop for JsRuntime {
    fn drop(&mut self) {
        unsafe {
            self.free_context();
            if !self.rt.is_null() {
                bw_set_interrupt_handler(self.rt, None, std::ptr::null_mut());
                bw_set_runtime_opaque(self.rt, std::ptr::null_mut());
                bw_free_runtime(self.rt);
                self.rt = std::ptr::null_mut();
            }
        }
    }
}

fn is_executable_script_type(raw: &str) -> bool {
    if raw.is_empty() {
        return true;
    }
    let lower = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "text/javascript"
            | "application/javascript"
            | "text/ecmascript"
            | "application/ecmascript"
            | "text/jscript"
            | "text/x-javascript"
            | "application/x-javascript"
    )
}
