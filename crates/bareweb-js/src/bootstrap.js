(function (host) {
    "use strict";

    const nodeCache = new Map();
    const nodeIds = new WeakMap();
    const listeners = new Map(); // key: number (-1 for window, 0 for document, >0 for node) -> Map(type, [{fn, once}])
    const propHandlers = new Map(); // key -> { onclick: fn, ... }
    const timers = new Map(); // id -> { fn, args, interval }
    let activeElementId = -1;
    let lastDispatchError = null;

    function recordDispatchError(err) {
        const message = err && err.message ? String(err.message) : String(err);
        const stack = err && err.stack ? String(err.stack) : "";
        lastDispatchError = stack && stack.indexOf(message) < 0 ? message + "\n" + stack : (stack || message);
        console.error(lastDispatchError);
    }

    function getListenerBucket(key, create) {
        let map = listeners.get(key);
        if (!map && create) {
            map = new Map();
            listeners.set(key, map);
        }
        return map;
    }

    function addListener(key, type, fn, options) {
        if (typeof fn !== "function" && !(fn && typeof fn.handleEvent === "function")) {
            return;
        }
        const map = getListenerBucket(key, true);
        let list = map.get(type);
        if (!list) {
            list = [];
            map.set(type, list);
        }
        const once = !!(options && typeof options === "object" && options.once);
        if (!list.some((item) => item.fn === fn)) {
            list.push({ fn, once });
        }
    }

    function removeListener(key, type, fn) {
        const map = getListenerBucket(key, false);
        if (!map) return;
        const list = map.get(type);
        if (!list) return;
        const idx = list.findIndex((item) => item.fn === fn);
        if (idx >= 0) list.splice(idx, 1);
    }

    function getPropHandler(key, name) {
        const bag = propHandlers.get(key);
        return bag ? (bag[name] || null) : null;
    }

    function setPropHandler(key, name, fn) {
        let bag = propHandlers.get(key);
        if (!bag) {
            bag = Object.create(null);
            propHandlers.set(key, bag);
        }
        bag[name] = typeof fn === "function" ? fn : null;
    }

    // --- Event / CustomEvent ---
    class Event {
        constructor(type, init) {
            const opts = init && typeof init === "object" ? init : {};
            this.type = String(type);
            this.bubbles = !!opts.bubbles;
            this.cancelable = !!opts.cancelable;
            this.composed = !!opts.composed;
            this.defaultPrevented = false;
            this.target = null;
            this.currentTarget = null;
            this.eventPhase = 0;
            this.timeStamp = Date.now();
            this._stopped = false;
            this._stoppedImmediate = false;
        }
        preventDefault() {
            if (this.cancelable) {
                this.defaultPrevented = true;
            }
        }
        stopPropagation() {
            this._stopped = true;
        }
        stopImmediatePropagation() {
            this._stopped = true;
            this._stoppedImmediate = true;
        }
        initEvent(type, bubbles, cancelable) {
            this.type = String(type);
            this.bubbles = !!bubbles;
            this.cancelable = !!cancelable;
        }
    }

    class CustomEvent extends Event {
        constructor(type, init) {
            super(type, init);
            const opts = init && typeof init === "object" ? init : {};
            this.detail = opts.detail !== undefined ? opts.detail : null;
        }
    }

    function keyToTarget(key) {
        if (key === -1) return windowObj;
        if (key === 0) return documentObj;
        return wrapNode(key);
    }

    function callSingleListener(target, fn, ev) {
        try {
            if (typeof fn === "function") {
                fn.call(target, ev);
            } else if (fn && typeof fn.handleEvent === "function") {
                fn.handleEvent(ev);
            }
        } catch (err) {
            recordDispatchError(err);
        }
    }

    function runInlineAttr(target, key, attrName, ev) {
        if (key <= 0) return;
        const code = host.getAttr(key, attrName);
        if (code === null || code === undefined || code === "") return;
        try {
            // Execute inline handler in global scope with `this` bound to the element and `event` arg.
            const fn = new Function("event", code);
            const ret = fn.call(target, ev);
            if (ret === false && ev.cancelable) {
                ev.preventDefault();
            }
        } catch (err) {
            recordDispatchError(err);
        }
    }

    function dispatchOnKey(key, ev) {
        const target = keyToTarget(key);
        if (!target) return !ev.defaultPrevented;
        ev.target = target;

        // Build bubble path: [key, parent, ..., document (0), window (-1)]
        const path = [];
        if (key === -1) {
            path.push(-1);
        } else if (key === 0) {
            path.push(0);
            if (ev.bubbles) path.push(-1);
        } else {
            path.push(key);
            if (ev.bubbles) {
                let cur = host.parentNode(key);
                while (cur > 0) {
                    path.push(cur);
                    cur = host.parentNode(cur);
                }
                path.push(0);
                path.push(-1);
            }
        }

        const handlerAttr = "on" + ev.type.toLowerCase();
        for (let i = 0; i < path.length; i++) {
            const curKey = path[i];
            const curTarget = keyToTarget(curKey);
            ev.currentTarget = curTarget;
            ev.eventPhase = i === 0 ? 2 : 3;

            // Property handler (e.g., el.onclick)
            const propFn = getPropHandler(curKey, handlerAttr);
            if (typeof propFn === "function") {
                try {
                    const ret = propFn.call(curTarget, ev);
                    if (ret === false && ev.cancelable) ev.preventDefault();
                } catch (err) {
                    recordDispatchError(err);
                }
                if (ev._stoppedImmediate) break;
            }

            // Inline HTML attribute handler (e.g., onclick="...")
            if (curKey > 0 && (handlerAttr === "onclick" || handlerAttr === "oninput" || handlerAttr === "onchange" || handlerAttr === "onsubmit" || handlerAttr === "onkeydown" || handlerAttr === "onkeyup")) {
                runInlineAttr(curTarget, curKey, handlerAttr, ev);
                if (ev._stoppedImmediate) break;
            }

            // addEventListener callbacks
            const map = getListenerBucket(curKey, false);
            if (map) {
                const list = map.get(ev.type);
                if (list && list.length > 0) {
                    const snapshot = list.slice();
                    for (let j = 0; j < snapshot.length; j++) {
                        const entry = snapshot[j];
                        if (entry.once) {
                            const idx = list.indexOf(entry);
                            if (idx >= 0) list.splice(idx, 1);
                        }
                        callSingleListener(curTarget, entry.fn, ev);
                        if (ev._stoppedImmediate) break;
                    }
                }
            }

            if (ev._stopped || ev._stoppedImmediate) break;
        }

        ev.currentTarget = null;
        ev.eventPhase = 0;
        return !ev.defaultPrevented;
    }

    // --- Style & Dataset Helpers ---
    function camelToKebab(name) {
        return name.replace(/[A-Z]/g, (m) => "-" + m.toLowerCase());
    }

    function kebabToCamel(name) {
        return name.replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
    }

    function parseStyleMap(cssText) {
        const map = new Map();
        if (!cssText) return map;
        const parts = cssText.split(";");
        for (let i = 0; i < parts.length; i++) {
            const p = parts[i];
            const colon = p.indexOf(":");
            if (colon <= 0) continue;
            const k = p.slice(0, colon).trim().toLowerCase();
            const v = p.slice(colon + 1).trim();
            if (k && v) map.set(k, v);
        }
        return map;
    }

    function serializeStyleMap(map) {
        const out = [];
        map.forEach((v, k) => {
            if (v !== "" && v !== null && v !== undefined) {
                out.push(k + ": " + v);
            }
        });
        return out.join("; ");
    }

    function createStyleProxy(id) {
        const base = {
            get cssText() {
                return host.getAttr(id, "style") || "";
            },
            set cssText(val) {
                if (val === null || val === undefined || String(val).trim() === "") {
                    host.removeAttr(id, "style");
                } else {
                    host.setAttr(id, "style", String(val));
                }
            },
            getPropertyValue(prop) {
                const map = parseStyleMap(host.getAttr(id, "style") || "");
                return map.get(String(prop).trim().toLowerCase()) || "";
            },
            setProperty(prop, val) {
                const k = String(prop).trim().toLowerCase();
                const map = parseStyleMap(host.getAttr(id, "style") || "");
                if (val === null || val === undefined || String(val).trim() === "") {
                    map.delete(k);
                } else {
                    map.set(k, String(val).trim());
                }
                const s = serializeStyleMap(map);
                if (s) host.setAttr(id, "style", s);
                else host.removeAttr(id, "style");
            },
            removeProperty(prop) {
                const k = String(prop).trim().toLowerCase();
                const map = parseStyleMap(host.getAttr(id, "style") || "");
                const prev = map.get(k) || "";
                map.delete(k);
                const s = serializeStyleMap(map);
                if (s) host.setAttr(id, "style", s);
                else host.removeAttr(id, "style");
                return prev;
            },
        };
        return new Proxy(base, {
            get(target, prop) {
                if (typeof prop !== "string" || prop in target) return target[prop];
                const map = parseStyleMap(host.getAttr(id, "style") || "");
                const k = camelToKebab(prop).toLowerCase();
                return map.get(k) || "";
            },
            set(target, prop, value) {
                if (prop === "cssText") {
                    target.cssText = value;
                    return true;
                }
                if (typeof prop !== "string") return false;
                const k = camelToKebab(prop).toLowerCase();
                target.setProperty(k, value);
                return true;
            },
        });
    }

    function createClassList(id) {
        function readClasses() {
            const raw = host.getAttr(id, "class") || "";
            return raw.split(/\s+/).filter((c) => c.length > 0);
        }
        function writeClasses(arr) {
            if (arr.length === 0) host.removeAttr(id, "class");
            else host.setAttr(id, "class", arr.join(" "));
        }
        return {
            get length() {
                return readClasses().length;
            },
            get value() {
                return host.getAttr(id, "class") || "";
            },
            set value(v) {
                host.setAttr(id, "class", String(v));
            },
            add(...tokens) {
                const arr = readClasses();
                for (let i = 0; i < tokens.length; i++) {
                    const t = String(tokens[i]).trim();
                    if (t && arr.indexOf(t) === -1) arr.push(t);
                }
                writeClasses(arr);
            },
            remove(...tokens) {
                const removeSet = new Set(tokens.map((t) => String(t).trim()));
                writeClasses(readClasses().filter((c) => !removeSet.has(c)));
            },
            toggle(token, force) {
                const t = String(token).trim();
                const arr = readClasses();
                const idx = arr.indexOf(t);
                const shouldAdd = force === undefined ? idx === -1 : !!force;
                if (shouldAdd && idx === -1) {
                    arr.push(t);
                    writeClasses(arr);
                    return true;
                }
                if (!shouldAdd && idx >= 0) {
                    arr.splice(idx, 1);
                    writeClasses(arr);
                    return false;
                }
                return shouldAdd;
            },
            contains(token) {
                return readClasses().indexOf(String(token).trim()) >= 0;
            },
            replace(oldToken, newToken) {
                const arr = readClasses();
                const idx = arr.indexOf(String(oldToken).trim());
                if (idx < 0) return false;
                arr[idx] = String(newToken).trim();
                writeClasses(arr);
                return true;
            },
            item(i) {
                return readClasses()[i] || null;
            },
            toString() {
                return host.getAttr(id, "class") || "";
            },
        };
    }

    function createDatasetProxy(id) {
        return new Proxy(Object.create(null), {
            get(_, prop) {
                if (typeof prop !== "string") return undefined;
                const val = host.getAttr(id, "data-" + camelToKebab(prop));
                return val === null ? undefined : val;
            },
            set(_, prop, value) {
                if (typeof prop !== "string") return false;
                host.setAttr(id, "data-" + camelToKebab(prop), String(value));
                return true;
            },
            deleteProperty(_, prop) {
                if (typeof prop !== "string") return false;
                host.removeAttr(id, "data-" + camelToKebab(prop));
                return true;
            },
            has(_, prop) {
                if (typeof prop !== "string") return false;
                return host.hasAttr(id, "data-" + camelToKebab(prop));
            },
        });
    }

    // --- DOM Nodes ---
    function getNodeId(node) {
        if (!node || typeof node !== "object") return -1;
        const id = nodeIds.get(node);
        return id === undefined ? -1 : id;
    }

    function wrapNode(id) {
        if (id < 0) return null;
        if (id === 0) return documentObj;
        const cached = nodeCache.get(id);
        if (cached) return cached;
        const kind = host.nodeType(id);
        let obj;
        if (kind === 1) {
            obj = new Element(id);
        } else if (kind === 3) {
            obj = new TextNode(id);
        } else if (kind === 11) {
            obj = new ShadowRoot(id);
        } else {
            obj = new CommentNode(id);
        }
        nodeCache.set(id, obj);
        return obj;
    }

    function wrapNodeList(ids) {
        if (!Array.isArray(ids)) return [];
        const out = [];
        for (let i = 0; i < ids.length; i++) {
            const w = wrapNode(ids[i]);
            if (w) out.push(w);
        }
        out.item = function (idx) {
            return idx >= 0 && idx < this.length ? this[idx] : null;
        };
        return out;
    }

    class NodeBase {
        constructor(id) {
            nodeIds.set(this, id);
        }
        get ownerDocument() { return documentObj; }
        get parentNode() {
            const pid = host.parentNode(getNodeId(this));
            return pid < 0 ? null : wrapNode(pid);
        }
        get parentElement() {
            const pid = host.parentNode(getNodeId(this));
            if (pid <= 0) return null;
            return host.nodeType(pid) === 1 ? wrapNode(pid) : null;
        }
        get nextSibling() {
            return wrapNode(host.nextSibling(getNodeId(this)));
        }
        get previousSibling() {
            return wrapNode(host.prevSibling(getNodeId(this)));
        }
        get childNodes() {
            return wrapNodeList(host.childNodes(getNodeId(this)));
        }
        get firstChild() {
            const kids = host.childNodes(getNodeId(this));
            return kids.length > 0 ? wrapNode(kids[0]) : null;
        }
        get lastChild() {
            const kids = host.childNodes(getNodeId(this));
            return kids.length > 0 ? wrapNode(kids[kids.length - 1]) : null;
        }
        remove() {
            host.removeNode(getNodeId(this));
        }
        cloneNode(deep) {
            const nid = host.cloneNode(getNodeId(this), !!deep);
            return wrapNode(nid);
        }
        contains(other) {
            const oid = getNodeId(other);
            if (oid < 0) return false;
            return host.contains(getNodeId(this), oid);
        }
        addEventListener(type, fn, options) {
            addListener(getNodeId(this), String(type), fn, options);
        }
        removeEventListener(type, fn) {
            removeListener(getNodeId(this), String(type), fn);
        }
        dispatchEvent(ev) {
            return dispatchOnKey(getNodeId(this), ev);
        }
    }

    class TextNode extends NodeBase {
        get nodeType() { return 3; }
        get nodeName() { return "#text"; }
        get data() { return host.getText(getNodeId(this)); }
        set data(v) { host.setText(getNodeId(this), String(v)); }
        get nodeValue() { return host.getText(getNodeId(this)); }
        set nodeValue(v) { host.setText(getNodeId(this), String(v)); }
        get textContent() { return host.getText(getNodeId(this)); }
        set textContent(v) { host.setText(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
    }

    class CommentNode extends NodeBase {
        get nodeType() { return 8; }
        get nodeName() { return "#comment"; }
        get data() { return host.getText(getNodeId(this)); }
        get nodeValue() { return host.getText(getNodeId(this)); }
        get textContent() { return host.getText(getNodeId(this)); }
    }

    class Element extends NodeBase {
        constructor(id) {
            super(id);
            this._classList = null;
            this._style = null;
            this._dataset = null;
        }
        get nodeType() { return 1; }
        get tagName() { return (host.tagName(getNodeId(this)) || "").toUpperCase(); }
        get nodeName() { return this.tagName; }
        get id() { return host.getAttr(getNodeId(this), "id") || ""; }
        set id(v) { host.setAttr(getNodeId(this), "id", String(v)); }
        get className() { return host.getAttr(getNodeId(this), "class") || ""; }
        set className(v) { host.setAttr(getNodeId(this), "class", String(v)); }
        get value() {
            const val = host.getAttr(getNodeId(this), "value");
            return val === null ? "" : val;
        }
        set value(v) {
            host.setAttr(getNodeId(this), "value", v === null || v === undefined ? "" : String(v));
        }
        get checked() { return host.hasAttr(getNodeId(this), "checked"); }
        set checked(v) {
            if (v) host.setAttr(getNodeId(this), "checked", "");
            else host.removeAttr(getNodeId(this), "checked");
        }
        get disabled() { return host.hasAttr(getNodeId(this), "disabled"); }
        set disabled(v) {
            if (v) host.setAttr(getNodeId(this), "disabled", "");
            else host.removeAttr(getNodeId(this), "disabled");
        }
        get href() { return host.getAttr(getNodeId(this), "href") || ""; }
        set href(v) { host.setAttr(getNodeId(this), "href", String(v)); }
        get src() { return host.getAttr(getNodeId(this), "src") || ""; }
        set src(v) { host.setAttr(getNodeId(this), "src", String(v)); }
        get type() { return host.getAttr(getNodeId(this), "type") || ""; }
        set type(v) { host.setAttr(getNodeId(this), "type", String(v)); }
        get name() { return host.getAttr(getNodeId(this), "name") || ""; }
        set name(v) { host.setAttr(getNodeId(this), "name", String(v)); }
        get placeholder() { return host.getAttr(getNodeId(this), "placeholder") || ""; }
        set placeholder(v) { host.setAttr(getNodeId(this), "placeholder", String(v)); }
        get alt() { return host.getAttr(getNodeId(this), "alt") || ""; }
        set alt(v) { host.setAttr(getNodeId(this), "alt", String(v)); }
        get title() { return host.getAttr(getNodeId(this), "title") || ""; }
        set title(v) { host.setAttr(getNodeId(this), "title", String(v)); }
        get textContent() { return host.getText(getNodeId(this)); }
        set textContent(v) { host.setText(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
        get innerText() { return host.getText(getNodeId(this)); }
        set innerText(v) { host.setText(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
        get innerHTML() { return host.getInnerHtml(getNodeId(this)); }
        set innerHTML(v) { host.setInnerHtml(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
        getAttribute(name) { return host.getAttr(getNodeId(this), String(name)); }
        setAttribute(name, val) { host.setAttr(getNodeId(this), String(name), String(val)); }
        removeAttribute(name) { host.removeAttr(getNodeId(this), String(name)); }
        hasAttribute(name) { return host.hasAttr(getNodeId(this), String(name)); }
        toggleAttribute(name, force) {
            const n = String(name);
            const has = host.hasAttr(getNodeId(this), n);
            const want = force === undefined ? !has : !!force;
            if (want) host.setAttr(getNodeId(this), n, "");
            else host.removeAttr(getNodeId(this), n);
            return want;
        }
        get classList() {
            if (!this._classList) this._classList = createClassList(getNodeId(this));
            return this._classList;
        }
        get style() {
            if (!this._style) this._style = createStyleProxy(getNodeId(this));
            return this._style;
        }
        set style(val) {
            if (val === null || val === undefined || String(val).trim() === "") {
                host.removeAttr(getNodeId(this), "style");
            } else {
                host.setAttr(getNodeId(this), "style", String(val));
            }
        }
        get dataset() {
            if (!this._dataset) this._dataset = createDatasetProxy(getNodeId(this));
            return this._dataset;
        }
        get children() {
            return wrapNodeList(host.elementChildren(getNodeId(this)));
        }
        get firstElementChild() {
            const els = host.elementChildren(getNodeId(this));
            return els.length > 0 ? wrapNode(els[0]) : null;
        }
        get lastElementChild() {
            const els = host.elementChildren(getNodeId(this));
            return els.length > 0 ? wrapNode(els[els.length - 1]) : null;
        }
        get nextElementSibling() {
            let cur = host.nextSibling(getNodeId(this));
            while (cur > 0) {
                if (host.nodeType(cur) === 1) return wrapNode(cur);
                cur = host.nextSibling(cur);
            }
            return null;
        }
        get previousElementSibling() {
            let cur = host.prevSibling(getNodeId(this));
            while (cur > 0) {
                if (host.nodeType(cur) === 1) return wrapNode(cur);
                cur = host.prevSibling(cur);
            }
            return null;
        }
        appendChild(child) {
            const cid = getNodeId(child);
            if (cid < 0) return child;
            host.appendChild(getNodeId(this), cid);
            return child;
        }
        removeChild(child) {
            const cid = getNodeId(child);
            if (cid < 0) return child;
            host.removeChild(getNodeId(this), cid);
            return child;
        }
        insertBefore(newChild, refChild) {
            const nid = getNodeId(newChild);
            const rid = refChild ? getNodeId(refChild) : -1;
            if (nid >= 0) host.insertBefore(getNodeId(this), nid, rid);
            return newChild;
        }
        replaceChild(newChild, oldChild) {
            const nid = getNodeId(newChild);
            const oid = getNodeId(oldChild);
            if (nid >= 0 && oid >= 0) host.replaceChild(getNodeId(this), nid, oid);
            return oldChild;
        }
        append(...nodes) {
            for (let i = 0; i < nodes.length; i++) {
                const n = nodes[i];
                if (typeof n === "string") {
                    host.appendChild(getNodeId(this), host.createText(n));
                } else {
                    this.appendChild(n);
                }
            }
        }
        prepend(...nodes) {
            const first = host.childNodes(getNodeId(this));
            const refId = first.length > 0 ? first[0] : -1;
            for (let i = 0; i < nodes.length; i++) {
                const n = nodes[i];
                const nid = typeof n === "string" ? host.createText(n) : getNodeId(n);
                if (nid >= 0) host.insertBefore(getNodeId(this), nid, refId);
            }
        }
        matches(selector) {
            return host.matches(getNodeId(this), String(selector));
        }
        closest(selector) {
            return wrapNode(host.closest(getNodeId(this), String(selector)));
        }
        querySelector(selector) {
            return wrapNode(host.querySelector(getNodeId(this), String(selector)));
        }
        querySelectorAll(selector) {
            return wrapNodeList(host.querySelectorAll(getNodeId(this), String(selector)));
        }
        getElementsByTagName(tag) {
            return wrapNodeList(host.querySelectorAll(getNodeId(this), String(tag)));
        }
        getElementsByClassName(cls) {
            const sel = String(cls).trim().split(/\s+/).filter(Boolean).map((c) => "." + c).join("");
            if (!sel) return wrapNodeList([]);
            return wrapNodeList(host.querySelectorAll(getNodeId(this), sel));
        }
        get onclick() { return getPropHandler(getNodeId(this), "onclick"); }
        set onclick(fn) { setPropHandler(getNodeId(this), "onclick", fn); }
        get onchange() { return getPropHandler(getNodeId(this), "onchange"); }
        set onchange(fn) { setPropHandler(getNodeId(this), "onchange", fn); }
        get oninput() { return getPropHandler(getNodeId(this), "oninput"); }
        set oninput(fn) { setPropHandler(getNodeId(this), "oninput", fn); }
        get onsubmit() { return getPropHandler(getNodeId(this), "onsubmit"); }
        set onsubmit(fn) { setPropHandler(getNodeId(this), "onsubmit", fn); }
        click() {
            const ev = new Event("click", { bubbles: true, cancelable: true });
            dispatchOnKey(getNodeId(this), ev);
        }
        focus() {
            activeElementId = getNodeId(this);
        }
        blur() {
            if (activeElementId === getNodeId(this)) activeElementId = -1;
        }
        submit() {
            const ev = new Event("submit", { bubbles: true, cancelable: true });
            dispatchOnKey(getNodeId(this), ev);
        }
        attachShadow(init) {
            const mode = init && typeof init === "object" ? String(init.mode || "") : "";
            if (mode !== "open" && mode !== "closed") {
                throw new TypeError("attachShadow requires mode 'open' or 'closed'");
            }
            const sr = host.attachShadow(getNodeId(this), mode);
            if (sr === -2) {
                throw new TypeError("attachShadow requires mode 'open' or 'closed'");
            }
            if (sr < 0) {
                throw new Error("Failed to execute 'attachShadow': Shadow root cannot be created on a host which already hosts a shadow tree.");
            }
            return wrapNode(sr);
        }
        get shadowRoot() {
            return wrapNode(host.shadowRoot(getNodeId(this)));
        }
    }

    class ShadowRoot extends NodeBase {
        get nodeType() { return 11; }
        get nodeName() { return "#document-fragment"; }
        get mode() { return host.shadowMode(getNodeId(this)) || "closed"; }
        get host() {
            const pid = host.parentNode(getNodeId(this));
            return pid > 0 ? wrapNode(pid) : null;
        }
        get innerHTML() { return host.getInnerHtml(getNodeId(this)); }
        set innerHTML(v) { host.setInnerHtml(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
        get textContent() { return host.getText(getNodeId(this)); }
        set textContent(v) { host.setText(getNodeId(this), v === null || v === undefined ? "" : String(v)); }
        get children() {
            return wrapNodeList(host.elementChildren(getNodeId(this)));
        }
        get firstElementChild() {
            const els = host.elementChildren(getNodeId(this));
            return els.length > 0 ? wrapNode(els[0]) : null;
        }
        get lastElementChild() {
            const els = host.elementChildren(getNodeId(this));
            return els.length > 0 ? wrapNode(els[els.length - 1]) : null;
        }
        appendChild(child) {
            const cid = getNodeId(child);
            if (cid < 0) return child;
            host.appendChild(getNodeId(this), cid);
            return child;
        }
        removeChild(child) {
            const cid = getNodeId(child);
            if (cid < 0) return child;
            host.removeChild(getNodeId(this), cid);
            return child;
        }
        append(...nodes) {
            for (let i = 0; i < nodes.length; i++) {
                const n = nodes[i];
                if (typeof n === "string") {
                    host.appendChild(getNodeId(this), host.createText(n));
                } else {
                    this.appendChild(n);
                }
            }
        }
        querySelector(selector) {
            return wrapNode(host.querySelector(getNodeId(this), String(selector)));
        }
        querySelectorAll(selector) {
            return wrapNodeList(host.querySelectorAll(getNodeId(this), String(selector)));
        }
        getElementById(id) {
            const target = String(id);
            if (!target) return null;
            return wrapNode(host.getElementByIdIn(getNodeId(this), target));
        }
        getElementsByTagName(tag) {
            return wrapNodeList(host.querySelectorAll(getNodeId(this), String(tag)));
        }
    }

    // --- Location ---
    function getLocParts() {
        try {
            return JSON.parse(host.getLocationJson());
        } catch (_) {
            return { href: "", protocol: "", host: "", hostname: "", port: "", pathname: "/", search: "", hash: "", origin: "" };
        }
    }

    const locationObj = {
        get href() { return getLocParts().href; },
        get protocol() { return getLocParts().protocol; },
        get host() { return getLocParts().host; },
        get hostname() { return getLocParts().hostname; },
        get port() { return getLocParts().port; },
        get pathname() { return getLocParts().pathname; },
        get search() { return getLocParts().search; },
        get hash() { return getLocParts().hash; },
        get origin() { return getLocParts().origin; },
        toString() { return getLocParts().href; },
        assign() {},
        replace() {},
        reload() {},
    };

    function makeHTMLDocument(ids) {
        const html = wrapNode(ids.html);
        const head = wrapNode(ids.head);
        const body = wrapNode(ids.body);
        const doc = {
            nodeType: 9,
            nodeName: "#document",
            documentElement: html,
            head,
            body,
            defaultView: globalThis,
            implementation: documentObj.implementation,
            createElement(tag) { return documentObj.createElement(tag); },
            createTextNode(text) { return documentObj.createTextNode(text); },
            createComment(text) { return documentObj.createComment(text); },
            createDocumentFragment() { return documentObj.createDocumentFragment(); },
            getElementById(id) { return html ? html.querySelector("#" + String(id)) : null; },
            querySelector(sel) { return html ? html.querySelector(sel) : null; },
            querySelectorAll(sel) { return html ? html.querySelectorAll(sel) : []; },
            getElementsByTagName(tag) { return html ? html.getElementsByTagName(tag) : []; },
        };
        return doc;
    }

    // --- Document ---
    const documentObj = {
        nodeType: 9,
        nodeName: "#document",
        get documentElement() { return wrapNode(host.documentElement()); },
        get head() { return wrapNode(host.head()); },
        get body() { return wrapNode(host.body()); },
        get title() { return host.getTitle(); },
        set title(v) { host.setTitle(String(v)); },
        get URL() { return locationObj.href; },
        get documentURI() { return locationObj.href; },
        get location() { return locationObj; },
        get readyState() { return host.getReadyState(); },
        get activeElement() { return activeElementId >= 0 ? wrapNode(activeElementId) : this.body; },
        getElementById(id) {
            const target = String(id);
            if (!target) return null;
            return wrapNode(host.getElementById(target));
        },
        querySelector(selector) {
            return wrapNode(host.querySelector(0, String(selector)));
        },
        querySelectorAll(selector) {
            return wrapNodeList(host.querySelectorAll(0, String(selector)));
        },
        getElementsByTagName(tag) {
            return wrapNodeList(host.querySelectorAll(0, String(tag)));
        },
        getElementsByClassName(cls) {
            const sel = String(cls).trim().split(/\s+/).filter(Boolean).map((c) => "." + c).join("");
            if (!sel) return wrapNodeList([]);
            return wrapNodeList(host.querySelectorAll(0, sel));
        },
        implementation: {
            createHTMLDocument(title) {
                const ids = JSON.parse(host.createHtmlDocument(title === undefined ? "" : String(title)));
                return makeHTMLDocument(ids);
            },
        },
        createElement(tag) {
            return wrapNode(host.createElement(String(tag)));
        },
        createTextNode(text) {
            return wrapNode(host.createText(String(text)));
        },
        createComment(text) {
            return wrapNode(host.createComment(String(text)));
        },
        createDocumentFragment() {
            return wrapNode(host.createDocumentFragment());
        },
        createEvent(name) {
            return new Event(name || "");
        },
        contains(other) {
            const oid = getNodeId(other);
            if (oid < 0) return false;
            return oid === 0 || host.contains(0, oid);
        },
        addEventListener(type, fn, options) {
            addListener(0, String(type), fn, options);
        },
        removeEventListener(type, fn) {
            removeListener(0, String(type), fn);
        },
        dispatchEvent(ev) {
            return dispatchOnKey(0, ev);
        },
    };
    nodeIds.set(documentObj, 0);

    // --- Minimal privacy-respecting Navigator ---
    const navigatorObj = {
        userAgent: "BareWeb/0.1",
        appName: "BareWeb",
        platform: "",
        doNotTrack: "1",
        language: "en",
        languages: Object.freeze(["en"]),
        webdriver: false,
        cookieEnabled: true,
        onLine: true,
        plugins: Object.freeze([]),
        mimeTypes: Object.freeze([]),
    };

    // --- History ---
    const historyEntries = [{ state: null, url: "" }];
    let historyIdx = 0;
    const historyObj = {
        get length() { return historyEntries.length; },
        get state() { return historyEntries[historyIdx] ? historyEntries[historyIdx].state : null; },
        pushState(state, _title, url) {
            historyEntries.splice(historyIdx + 1);
            historyEntries.push({ state: state === undefined ? null : state, url: url ? String(url) : "" });
            historyIdx = historyEntries.length - 1;
        },
        replaceState(state, _title, url) {
            historyEntries[historyIdx] = { state: state === undefined ? null : state, url: url ? String(url) : "" };
        },
        back() {
            if (historyIdx > 0) historyIdx--;
        },
        forward() {
            if (historyIdx < historyEntries.length - 1) historyIdx++;
        },
        go(delta) {
            const d = Number(delta) || 0;
            const next = Math.max(0, Math.min(historyEntries.length - 1, historyIdx + d));
            historyIdx = next;
        },
    };

    // --- In-memory per-origin Storage ---
    function createStorage(isLocal) {
        const target = {
            get length() { return host.storageLen(isLocal); },
            getItem(key) {
                const v = host.storageGet(isLocal, String(key));
                return v === undefined ? null : v;
            },
            setItem(key, value) {
                host.storageSet(isLocal, String(key), String(value));
            },
            removeItem(key) {
                host.storageRemove(isLocal, String(key));
            },
            clear() {
                host.storageClear(isLocal);
            },
            key(index) {
                const k = host.storageKey(isLocal, Number(index) | 0);
                return k === undefined ? null : k;
            },
        };
        return new Proxy(target, {
            get(t, prop) {
                if (typeof prop !== "string" || prop in t) return t[prop];
                const v = host.storageGet(isLocal, prop);
                return v === undefined ? undefined : v;
            },
            set(t, prop, value) {
                if (typeof prop !== "string") return false;
                if (prop in t) {
                    t[prop] = value;
                    return true;
                }
                host.storageSet(isLocal, prop, String(value));
                return true;
            },
            deleteProperty(t, prop) {
                if (typeof prop === "string" && !(prop in t)) {
                    host.storageRemove(isLocal, prop);
                    return true;
                }
                return false;
            },
        });
    }

    const localStorageObj = createStorage(true);
    const sessionStorageObj = createStorage(false);

    // --- Console (captured in Rust ring buffer, never stdout) ---
    function formatArg(a) {
        if (typeof a === "string") return a;
        if (a === null) return "null";
        if (a === undefined) return "undefined";
        if (typeof a === "object") {
            try { return JSON.stringify(a); } catch (_) { return String(a); }
        }
        return String(a);
    }
    const consoleObj = {
        log(...args) { host.consolePush("log", args.map(formatArg).join(" ")); },
        info(...args) { host.consolePush("info", args.map(formatArg).join(" ")); },
        warn(...args) { host.consolePush("warn", args.map(formatArg).join(" ")); },
        error(...args) { host.consolePush("error", args.map(formatArg).join(" ")); },
        debug(...args) { host.consolePush("debug", args.map(formatArg).join(" ")); },
    };

    // --- Timers ---
    function setTimeoutFn(fn, delay, ...args) {
        if (typeof fn !== "function") {
            const code = String(fn);
            fn = () => (0, eval)(code);
        }
        const ms = Math.max(0, Number(delay) || 0);
        const id = host.setTimer(ms, false);
        if (id > 0) {
            timers.set(id, { fn, args, interval: false });
        }
        return id;
    }

    function setIntervalFn(fn, delay, ...args) {
        if (typeof fn !== "function") {
            const code = String(fn);
            fn = () => (0, eval)(code);
        }
        const ms = Math.max(1, Number(delay) || 1);
        const id = host.setTimer(ms, true);
        if (id > 0) {
            timers.set(id, { fn, args, interval: true });
        }
        return id;
    }

    function clearTimerFn(id) {
        const nid = Number(id) | 0;
        timers.delete(nid);
        host.clearTimer(nid);
    }

    function queueMicrotaskFn(fn) {
        if (typeof fn !== "function") throw new TypeError("queueMicrotask expects a function");
        Promise.resolve().then(fn);
    }

    // --- XMLHttpRequest routed through the same host fetch path as fetch() ---
    function XMLHttpRequest() {
        this.readyState = 0;
        this.status = 0;
        this.statusText = "";
        this.responseText = "";
        this.response = "";
        this.responseURL = "";
        this.timeout = 0;
        this.withCredentials = false;
        this.onreadystatechange = null;
        this.onload = null;
        this.onerror = null;
        this.onloadend = null;
        this._method = "GET";
        this._url = "";
        this._headers = [];
        this._listeners = { readystatechange: [], load: [], error: [], loadend: [] };
        this._aborted = false;
        this._responseHeaders = [];
    }
    XMLHttpRequest.UNSENT = 0;
    XMLHttpRequest.OPENED = 1;
    XMLHttpRequest.HEADERS_RECEIVED = 2;
    XMLHttpRequest.LOADING = 3;
    XMLHttpRequest.DONE = 4;
    XMLHttpRequest.prototype.UNSENT = 0;
    XMLHttpRequest.prototype.OPENED = 1;
    XMLHttpRequest.prototype.HEADERS_RECEIVED = 2;
    XMLHttpRequest.prototype.LOADING = 3;
    XMLHttpRequest.prototype.DONE = 4;
    XMLHttpRequest.prototype.open = function (method, url) {
        this._method = String(method || "GET").toUpperCase();
        this._url = String(url || "");
        this.readyState = 1;
        this._notify("readystatechange");
    };
    XMLHttpRequest.prototype.setRequestHeader = function (name, value) {
        this._headers.push([String(name), String(value)]);
    };
    XMLHttpRequest.prototype.getResponseHeader = function (name) {
        const key = String(name).toLowerCase();
        for (let i = 0; i < this._responseHeaders.length; i++) {
            if (String(this._responseHeaders[i][0]).toLowerCase() === key) {
                return this._responseHeaders[i][1];
            }
        }
        return null;
    };
    XMLHttpRequest.prototype.getAllResponseHeaders = function () {
        return this._responseHeaders.map((p) => p[0] + ": " + p[1]).join("\r\n");
    };
    XMLHttpRequest.prototype.addEventListener = function (type, fn) {
        const t = String(type);
        if (!this._listeners[t]) this._listeners[t] = [];
        if (typeof fn === "function") this._listeners[t].push(fn);
    };
    XMLHttpRequest.prototype.removeEventListener = function (type, fn) {
        const list = this._listeners[String(type)];
        if (!list) return;
        const idx = list.indexOf(fn);
        if (idx >= 0) list.splice(idx, 1);
    };
    XMLHttpRequest.prototype.abort = function () {
        this._aborted = true;
        this.readyState = 0;
    };
    XMLHttpRequest.prototype._notify = function (type) {
        const ev = { type: type, target: this, currentTarget: this };
        const prop = this["on" + type];
        if (typeof prop === "function") {
            try { prop.call(this, ev); } catch (err) { recordDispatchError(err); }
        }
        const list = this._listeners[type] || [];
        for (let i = 0; i < list.length; i++) {
            try { list[i].call(this, ev); } catch (err) { recordDispatchError(err); }
        }
    };
    XMLHttpRequest.prototype.send = function (body) {
        if (this._aborted) return;
        try {
            const raw = host.fetch(
                this._url,
                this._method,
                JSON.stringify(this._headers),
                body === undefined || body === null ? null : String(body)
            );
            const data = JSON.parse(raw);
            if (data.error) {
                this.status = 0;
                this.statusText = String(data.error);
                this.readyState = 4;
                this._notify("readystatechange");
                this._notify("error");
                this._notify("loadend");
                return;
            }
            this.status = data.status | 0;
            this.statusText = data.statusText || "";
            this.responseText = data.body || "";
            this.response = this.responseText;
            this.responseURL = data.url || this._url;
            this._responseHeaders = Array.isArray(data.headers) ? data.headers : [];
            this.readyState = 4;
            this._notify("readystatechange");
            this._notify("load");
            this._notify("loadend");
        } catch (err) {
            this.status = 0;
            this.readyState = 4;
            this._notify("readystatechange");
            this._notify("error");
            this._notify("loadend");
        }
    };

    function DateTimeFormat(locales, options) {
        if (!(this instanceof DateTimeFormat)) {
            return new DateTimeFormat(locales, options);
        }
        this._locales = locales;
        this._options = options && typeof options === "object" ? options : {};
    }
    DateTimeFormat.prototype.resolvedOptions = function () {
        return {
            locale: "en",
            calendar: "gregory",
            numberingSystem: "latn",
            timeZone: "UTC",
            hour12: false,
        };
    };
    DateTimeFormat.prototype.format = function (date) {
        const d = date instanceof Date ? date : new Date(date === undefined ? Date.now() : date);
        return isNaN(d.getTime()) ? "Invalid Date" : d.toISOString();
    };
    const IntlObj = {
        DateTimeFormat: DateTimeFormat,
    };

    function getComputedStyleFn(el) {
        const id = getNodeId(el);
        const decl = {
            getPropertyValue(prop) {
                if (id < 0) return "";
                return host.getComputedStyle(id, String(prop || "").toLowerCase()) || "";
            },
        };
        return new Proxy(decl, {
            get(target, prop) {
                if (typeof prop !== "string" || prop in target) return target[prop];
                return target.getPropertyValue(camelToKebab(prop));
            },
        });
    }

    function matchMediaFn(query) {
        const q = String(query || "");
        return {
            media: q,
            matches: false,
            onchange: null,
            addListener() {},
            removeListener() {},
            addEventListener() {},
            removeEventListener() {},
            dispatchEvent() { return true; },
        };
    }

    const cryptoObj = {
        getRandomValues(arr) {
            if (!arr || typeof arr.length !== "number") {
                throw new TypeError("Expected an array-like object");
            }
            for (let i = 0; i < arr.length; i++) {
                arr[i] = (Math.random() * 256) & 255;
            }
            return arr;
        },
        randomUUID() {
            const hex = [];
            for (let i = 0; i < 16; i++) hex.push(((Math.random() * 256) & 255).toString(16).padStart(2, "0"));
            hex[6] = ((parseInt(hex[6], 16) & 0x0f) | 0x40).toString(16).padStart(2, "0");
            hex[8] = ((parseInt(hex[8], 16) & 0x3f) | 0x80).toString(16).padStart(2, "0");
            return hex.slice(0, 4).join("") + "-" + hex.slice(4, 6).join("") + "-" + hex.slice(6, 8).join("") + "-" + hex.slice(8, 10).join("") + "-" + hex.slice(10, 16).join("");
        },
    };

    // --- fetch() strictly routed through bareweb-net::HttpClient ---
    function makeHeaders(pairs) {
        const map = new Map();
        if (Array.isArray(pairs)) {
            for (let i = 0; i < pairs.length; i++) {
                const pair = pairs[i];
                if (Array.isArray(pair) && pair.length >= 2) {
                    map.set(String(pair[0]).toLowerCase(), String(pair[1]));
                }
            }
        }
        return {
            get(name) {
                const v = map.get(String(name).toLowerCase());
                return v === undefined ? null : v;
            },
            has(name) {
                return map.has(String(name).toLowerCase());
            },
            entries() {
                return map.entries();
            },
        };
    }

    function fetchFn(input, options) {
        const url = typeof input === "string" ? input : (input && input.url ? String(input.url) : String(input));
        const opts = options && typeof options === "object" ? options : {};
        const method = opts.method ? String(opts.method).toUpperCase() : "GET";
        const headersList = [];
        if (opts.headers && typeof opts.headers === "object") {
            if (typeof opts.headers.entries === "function") {
                for (const [k, v] of opts.headers.entries()) {
                    headersList.push([String(k), String(v)]);
                }
            } else {
                const keys = Object.keys(opts.headers);
                for (let i = 0; i < keys.length; i++) {
                    headersList.push([keys[i], String(opts.headers[keys[i]])]);
                }
            }
        }
        const body = opts.body === undefined || opts.body === null ? null : String(opts.body);
        try {
            const raw = host.fetch(url, method, JSON.stringify(headersList), body);
            const data = JSON.parse(raw);
            if (data.error) {
                return Promise.reject(new TypeError(data.error));
            }
            const bodyText = data.body || "";
            const status = data.status | 0;
            const resp = {
                ok: status >= 200 && status < 300,
                status,
                statusText: data.statusText || "",
                url: data.url || url,
                headers: makeHeaders(data.headers),
                text() { return Promise.resolve(bodyText); },
                json() {
                    try {
                        return Promise.resolve(JSON.parse(bodyText));
                    } catch (e) {
                        return Promise.reject(e);
                    }
                },
            };
            return Promise.resolve(resp);
        } catch (err) {
            return Promise.reject(new TypeError(String(err && err.message ? err.message : err)));
        }
    }

    // --- btoa / atob ---
    const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    function btoaFn(input) {
        const str = String(input);
        let out = "";
        for (let i = 0; i < str.length; i += 3) {
            const a = str.charCodeAt(i);
            const b = i + 1 < str.length ? str.charCodeAt(i + 1) : NaN;
            const c = i + 2 < str.length ? str.charCodeAt(i + 2) : NaN;
            if (a > 255 || (!isNaN(b) && b > 255) || (!isNaN(c) && c > 255)) {
                throw new Error("InvalidCharacterError");
            }
            const triple = (a << 16) | ((isNaN(b) ? 0 : b) << 8) | (isNaN(c) ? 0 : c);
            out += B64[(triple >> 18) & 63];
            out += B64[(triple >> 12) & 63];
            out += isNaN(b) ? "=" : B64[(triple >> 6) & 63];
            out += isNaN(c) ? "=" : B64[triple & 63];
        }
        return out;
    }

    function atobFn(input) {
        const str = String(input).replace(/[\t\n\f\r ]+/g, "").replace(/=+$/, "");
        if (str.length % 4 === 1) throw new Error("InvalidCharacterError");
        let out = "";
        let bc = 0;
        let bs = 0;
        for (let i = 0; i < str.length; i++) {
            const idx = B64.indexOf(str[i]);
            if (idx === -1) throw new Error("InvalidCharacterError");
            bs = bc % 4 ? bs * 64 + idx : idx;
            if (bc++ % 4) {
                out += String.fromCharCode(255 & (bs >> ((-2 * bc) & 6)));
            }
        }
        return out;
    }

    // --- URLSearchParams / URL ---
    class URLSearchParams {
        constructor(init) {
            this._pairs = [];
            if (typeof init === "string") {
                const s = init.startsWith("?") ? init.slice(1) : init;
                if (s) {
                    const parts = s.split("&");
                    for (let i = 0; i < parts.length; i++) {
                        if (!parts[i]) continue;
                        const eq = parts[i].indexOf("=");
                        const k = decodeURIComponent((eq >= 0 ? parts[i].slice(0, eq) : parts[i]).replace(/\+/g, " "));
                        const v = decodeURIComponent((eq >= 0 ? parts[i].slice(eq + 1) : "").replace(/\+/g, " "));
                        this._pairs.push([k, v]);
                    }
                }
            } else if (Array.isArray(init)) {
                for (let i = 0; i < init.length; i++) {
                    this._pairs.push([String(init[i][0]), String(init[i][1])]);
                }
            } else if (init && typeof init === "object") {
                const keys = Object.keys(init);
                for (let i = 0; i < keys.length; i++) {
                    this._pairs.push([keys[i], String(init[keys[i]])]);
                }
            }
        }
        get(k) {
            const key = String(k);
            for (let i = 0; i < this._pairs.length; i++) {
                if (this._pairs[i][0] === key) return this._pairs[i][1];
            }
            return null;
        }
        getAll(k) {
            const key = String(k);
            return this._pairs.filter((p) => p[0] === key).map((p) => p[1]);
        }
        has(k) {
            return this.get(k) !== null;
        }
        set(k, v) {
            const key = String(k);
            const val = String(v);
            let found = false;
            this._pairs = this._pairs.filter((p) => {
                if (p[0] === key) {
                    if (!found) {
                        found = true;
                        p[1] = val;
                        return true;
                    }
                    return false;
                }
                return true;
            });
            if (!found) this._pairs.push([key, val]);
        }
        append(k, v) {
            this._pairs.push([String(k), String(v)]);
        }
        delete(k) {
            const key = String(k);
            this._pairs = this._pairs.filter((p) => p[0] !== key);
        }
        toString() {
            return this._pairs.map(([k, v]) => encodeURIComponent(k) + "=" + encodeURIComponent(v)).join("&");
        }
    }

    class URL {
        constructor(url, base) {
            const raw = host.parseUrlJson(String(url), base === undefined ? "" : String(base));
            const p = JSON.parse(raw);
            if (p.error) throw new TypeError(p.error);
            this.href = p.href;
            this.protocol = p.protocol;
            this.host = p.host;
            this.hostname = p.hostname;
            this.port = p.port;
            this.pathname = p.pathname;
            this.search = p.search;
            this.hash = p.hash;
            this.origin = p.origin;
            this.searchParams = new URLSearchParams(p.search);
        }
        toString() {
            return this.href;
        }
    }

    // --- Wire global window object ---
    const windowObj = globalThis;
    windowObj.window = windowObj;
    windowObj.self = windowObj;
    windowObj.document = documentObj;
    windowObj.location = locationObj;
    windowObj.navigator = navigatorObj;
    windowObj.history = historyObj;
    windowObj.localStorage = localStorageObj;
    windowObj.sessionStorage = sessionStorageObj;
    windowObj.console = consoleObj;
    windowObj.Event = Event;
    windowObj.CustomEvent = CustomEvent;
    windowObj.Element = Element;
    windowObj.ShadowRoot = ShadowRoot;
    windowObj.Node = NodeBase;
    windowObj.Text = TextNode;
    windowObj.setTimeout = setTimeoutFn;
    windowObj.clearTimeout = clearTimerFn;
    windowObj.setInterval = setIntervalFn;
    windowObj.clearInterval = clearTimerFn;
    windowObj.queueMicrotask = queueMicrotaskFn;
    windowObj.fetch = fetchFn;
    windowObj.XMLHttpRequest = XMLHttpRequest;
    windowObj.Intl = IntlObj;
    windowObj.matchMedia = matchMediaFn;
    windowObj.getComputedStyle = getComputedStyleFn;
    windowObj.crypto = cryptoObj;
    windowObj.HTMLScriptElement = Element;
    windowObj.HTMLElement = Element;
    windowObj.defaultView = windowObj;
    documentObj.defaultView = windowObj;
    windowObj.btoa = btoaFn;
    windowObj.atob = atobFn;
    windowObj.URL = URL;
    windowObj.URLSearchParams = URLSearchParams;
    windowObj.addEventListener = function (type, fn, options) {
        addListener(-1, String(type), fn, options);
    };
    windowObj.removeEventListener = function (type, fn) {
        removeListener(-1, String(type), fn);
    };
    windowObj.dispatchEvent = function (ev) {
        return dispatchOnKey(-1, ev);
    };

    // --- Private Rust-only control handle (never exposed on globalThis) ---
    return {
        dispatchEvent(targetKey, eventType, bubbles, cancelable) {
            lastDispatchError = null;
            const ev = new Event(String(eventType), { bubbles: !!bubbles, cancelable: !!cancelable });
            const notCancelled = dispatchOnKey(targetKey | 0, ev);
            if (lastDispatchError) {
                const err = lastDispatchError;
                lastDispatchError = null;
                throw new Error(err);
            }
            return notCancelled;
        },
        invokeTimer(timerId) {
            const entry = timers.get(timerId);
            if (!entry) return;
            if (!entry.interval) timers.delete(timerId);
            try {
                entry.fn.apply(windowObj, entry.args);
            } catch (err) {
                console.error(err && err.stack ? String(err.stack) : String(err));
            }
        },
    };
})
