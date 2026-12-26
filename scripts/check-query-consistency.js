// 快速输入与执行一致性回归：查询代次闸门（纯逻辑）+ 用最小 DOM/IPC 桩驱动真实 app.js。
// 用法：node scripts/check-query-consistency.js   （非零退出表示有问题）
// 对应 spec：docs/specs/2026-12-26-search-consistency.md 的三条验收标准。
'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');
const assert = require('assert');

const root = path.join(__dirname, '..');
const gateLib = require(path.join(root, 'frontend', 'query-consistency.js'));
const appSource = fs.readFileSync(path.join(root, 'frontend', 'app.js'), 'utf8');

let passed = 0;
const failures = [];
function ok(name, fn) {
  try {
    fn();
    passed++;
    console.log('  ok  ' + name);
  } catch (e) {
    failures.push(name + ': ' + (e && e.stack ? e.stack.split('\n')[0] : e));
    console.log('  FAIL ' + name + ': ' + (e && e.message ? e.message : e));
  }
}
async function okAsync(name, fn) {
  try {
    await fn();
    passed++;
    console.log('  ok  ' + name);
  } catch (e) {
    failures.push(name + ': ' + (e && e.stack ? e.stack.split('\n')[0] : e));
    console.log('  FAIL ' + name + ': ' + (e && e.message ? e.message : e));
  }
}

// ---------------- 1) 纯逻辑：查询代次闸门 ----------------
console.log('==> 查询代次闸门（纯逻辑）');

function hit(id, extra) {
  return Object.assign({
    kind: 'app', id: id, title: id, subtitle: '', score: 1, reason: '',
    icon: null, group: null, source: 'start_menu', payload: { type: 'launch', target: { kind: 'exe', path: id } }
  }, extra || {});
}

ok('A→B→A 逆序返回：只有末次 A 被接受，旧成功与旧错误被忽略', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  const a1 = g.token(); g.begin('a');
  g.bumpQuery();
  const b = g.token(); g.begin('b');
  g.bumpQuery();
  const a2 = g.token(); g.begin('a');
  assert.strictEqual(g.succeed(a2, 'a').accepted, true);
  assert.strictEqual(g.succeed(a1, 'a').accepted, false);
  assert.strictEqual(g.fail(b, 'b').accepted, false);
  assert.strictEqual(g.succeed(a1, 'a').accepted, false);
  assert.strictEqual(g.canFallback(), true);
  assert.strictEqual(g.isFresh(), true);
});

ok('失败结果不获得路径兜底资格，旧代次失败不影响当前成功态', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  const t = g.token(); g.begin('x');
  assert.strictEqual(g.fail(t, 'x').accepted, true);
  assert.strictEqual(g.canFallback(), false);
  assert.strictEqual(g.isFresh(), true);
  g.bumpQuery();
  const t2 = g.token(); g.begin('x');
  g.succeed(t2, 'x');
  assert.strictEqual(g.canFallback(), true);
});

ok('同代同文本在途请求复用；文本/代次变化才新发', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  assert.strictEqual(g.begin('abc').reused, false);
  assert.strictEqual(g.begin('abc').reused, true);
  assert.strictEqual(g.inflightText(), 'abc');
  g.bumpQuery();
  assert.strictEqual(g.begin('abc').reused, false);
  assert.strictEqual(g.begin('abcd').reused, false);
});

ok('挂起执行最多一次，成功时只触发一次；输入再变则取消', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  const t = g.token(); g.begin('q');
  assert.strictEqual(g.pend('q'), true);
  assert.strictEqual(g.pend('q'), false);
  const r = g.succeed(t, 'q');
  assert.strictEqual(r.run, true);
  const g2 = gateLib.createSearchGate();
  g2.bumpQuery();
  const t2 = g2.token(); g2.begin('q');
  g2.pend('q');
  g2.bumpQuery();
  const t3 = g2.token(); g2.begin('q');
  const res = g2.succeed(t3, 'q');
  assert.strictEqual(res.run, false);
  assert.strictEqual(g2.hasPending(), false);
});

ok('清空/隐藏/切换面板使旧请求与挂起失效，但已完成结果仍属当前输入', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  const t = g.token(); g.begin('q');
  g.succeed(t, 'q');
  g.invalidateRequests();
  assert.strictEqual(g.isFresh(), true);
  assert.strictEqual(g.isStaleRow(g.gen()), false);
  const t2 = g.token(); g.begin('q2');
  g.pend('q2');
  g.invalidateRequests();
  assert.strictEqual(g.pend('q2'), true);
  assert.strictEqual(g.succeed(t2, 'q2').accepted, false);
});

ok('非主查询接管（窗口操作/插件输出）后行有效但无路径兜底', () => {
  const g = gateLib.createSearchGate();
  g.bumpQuery();
  g.adoptHits();
  assert.strictEqual(g.isFresh(), true);
  assert.strictEqual(g.isStaleRow(g.gen()), false);
  assert.strictEqual(g.canFallback(), false);
  assert.strictEqual(g.acceptFile(g.token()), true);
});

ok('输入法组合中的 Enter 被拦截（composing / isComposing / keyCode 229）', () => {
  assert.strictEqual(gateLib.enterBlockedByIme({}, true), true);
  assert.strictEqual(gateLib.enterBlockedByIme({ isComposing: true }, false), true);
  assert.strictEqual(gateLib.enterBlockedByIme({ keyCode: 229 }, false), true);
  assert.strictEqual(gateLib.enterBlockedByIme({ keyCode: 13 }, false), false);
  assert.strictEqual(gateLib.enterBlockedByIme(null, false), false);
});

ok('文件追加保持当前选中 ID、去重且不改原顺序', () => {
  const base = [hit('a'), hit('b'), hit('c')];
  const merged = gateLib.appendFileHits(base, [hit('b'), hit('f1'), hit('f2'), hit('f1')], 1);
  assert.deepStrictEqual(merged.hits.map((h) => h.id), ['a', 'b', 'c', 'f1', 'f2']);
  assert.strictEqual(merged.active, 1);
  assert.strictEqual(merged.changed, true);
  const same = gateLib.appendFileHits(base, [hit('a')], 2);
  assert.strictEqual(same.changed, false);
  assert.strictEqual(same.active, 2);
  const none = gateLib.appendFileHits([], [hit('f1')], 0);
  assert.strictEqual(none.active, 0);
});

// ---------------- 2) 最小 DOM / IPC 桩 ----------------
function makeDom() {
  function el(tag, id) {
    const node = {
      tagName: tag.toUpperCase(),
      id: id || '',
      children: [],
      parentNode: null,
      dataset: {},
      attributes: {},
      listeners: {},
      style: {},
      hidden: false,
      disabled: false,
      value: '',
      className: '',
      _text: '',
      scrollTop: 0,
      offsetTop: 0,
      offsetHeight: 20,
      clientHeight: 100,
      offsetWidth: 100,
      title: '',
      classList: {
        add(c) { const s = new Set(node.className.split(/\s+/).filter(Boolean)); s.add(c); node.className = [...s].join(' '); },
        remove(c) { node.className = node.className.split(/\s+/).filter((x) => x && x !== c).join(' '); },
        contains(c) { return node.className.split(/\s+/).includes(c); }
      },
      setAttribute(k, v) { node.attributes[k] = String(v); },
      getAttribute(k) { return node.attributes[k]; },
      addEventListener(type, fn) { (node.listeners[type] = node.listeners[type] || []).push(fn); },
      removeEventListener(type, fn) {
        const a = node.listeners[type] || [];
        node.listeners[type] = a.filter((x) => x !== fn);
      },
      appendChild(child) { child.parentNode = node; node.children.push(child); return child; },
      insertBefore(child, ref) {
        child.parentNode = node;
        const i = ref ? node.children.indexOf(ref) : -1;
        if (i < 0) node.children.push(child); else node.children.splice(i, 0, child);
        return child;
      },
      remove() {
        if (node.parentNode) {
          node.parentNode.children = node.parentNode.children.filter((x) => x !== node);
          node.parentNode = null;
        }
      },
      contains(other) {
        if (other === node) return true;
        return node.children.some((c) => c.contains(other));
      },
      querySelectorAll(sel) {
        const out = [];
        (function walk(n) {
          for (const c of n.children) {
            if (matches(c, sel)) out.push(c);
            walk(c);
          }
        })(node);
        return out;
      },
      querySelector(sel) { return node.querySelectorAll(sel)[0] || null; },
      getBoundingClientRect() { return { left: 0, top: 0, right: 100, bottom: 20, width: 100, height: 20 }; },
      compareDocumentPosition() { return 4; },
      setPointerCapture() {},
      focus() {},
      select() {},
      dispatch(type, ev) {
        for (const fn of (node.listeners[type] || []).slice()) fn(ev || {});
      }
    };
    Object.defineProperty(node, 'textContent', {
      get() { return node._text; },
      set(v) { node._text = String(v); }
    });
    Object.defineProperty(node, 'innerHTML', {
      get() { return node._html || ''; },
      set(v) { node._html = String(v); node.children = []; }
    });
    node.nextSibling = () => null;
    return node;
  }
  function matches(node, sel) {
    const s = sel.trim();
    if (s === '[data-index]') return node.dataset.index !== undefined;
    const di = /^\[data-index="(\d+)"\]$/.exec(s);
    if (di) return String(node.dataset.index) === di[1];
    if (s === '[data-icon]') return node.dataset.icon !== undefined;
    if (s === '.tile') return node.className.split(/\s+/).includes('tile');
    if (s === '.row-file') return node.className.split(/\s+/).includes('row-file');
    if (s === '.avatar') return node.className.split(/\s+/).includes('avatar');
    if (s === '.section-clear') return node.className.split(/\s+/).includes('section-clear');
    if (s === '.tile-remove') return node.className.split(/\s+/).includes('tile-remove');
    const m = /^\[data-index="(\d+)"\]\s+\.row-file$/.exec(s);
    if (m) return false;
    return false;
  }
  const byId = {};
  ['q', 'results', 'empty', 'status', 'toast', 'btn-settings'].forEach((id) => {
    byId[id] = el(id === 'q' ? 'input' : 'div', id);
  });
  const doc = {
    hidden: false,
    listeners: {},
    getElementById(id) { return byId[id] || null; },
    createElement(tag) { return el(tag); },
    addEventListener(type, fn) { (doc.listeners[type] = doc.listeners[type] || []).push(fn); },
    dispatch(type, ev) { for (const fn of (doc.listeners[type] || []).slice()) fn(ev || {}); }
  };
  doc.body = el('body');
  return { doc, byId, el };
}

function makeHarness() {
  const { doc, byId, el } = makeDom();
  const calls = [];
  const listeners = {};
  const pending = {}; // cmd -> array of deferreds for search
  const timers = [];
  const win = {
    addEventListener() {},
    removeEventListener() {},
    innerWidth: 600,
    innerHeight: 400
  };
  const tauri = {
    invoke(cmd, payload) {
      calls.push({ cmd, payload });
      if (cmd === 'plugin:event|listen') {
        // handler 的 event 名由 registerListener 时给出，这里靠 payload.event 反查
        listeners[payload.event] = payload.handler;
        return Promise.resolve(1);
      }
      if (cmd === 'search') {
        return new Promise((resolve, reject) => {
          const q = (payload && payload.query) || '';
          (pending[q] = pending[q] || []).push({ resolve, reject });
        });
      }
      if (cmd === 'search_files') {
        return new Promise((resolve, reject) => {
          const q = (payload && payload.query) || '';
          (pending['files:' + q] = pending['files:' + q] || []).push({ resolve, reject });
        });
      }
      if (cmd === 'get_settings') return Promise.resolve({ tools: [] });
      if (cmd === 'invoke_hit') return Promise.resolve({ message: '已执行' });
      return Promise.resolve(null);
    },
    transformCallback(fn) { return fn; }
  };
  win.__TAURI_INTERNALS__ = tauri;
  win.eftoI18n = {
    t(k, fb) { return fb != null ? fb : k; },
    tf(k, vars, fb) { return fb != null ? fb : k; },
    ready: Promise.resolve()
  };
  win.EftoQueryGate = gateLib;
  const sandbox = {
    window: win,
    document: doc,
    setTimeout(fn, ms) { const id = timers.length; timers.push({ id, fn, ms, cleared: false }); return id; },
    clearTimeout(id) { if (timers[id]) timers[id].cleared = true; },
    Promise, Date, Math, JSON, Number, String, Array, Object, RegExp, Error,
    console,
    location: { reload() {} }
  };
  sandbox.globalThis = sandbox;
  // 让 app.js 里的 window.setTimeout 等使用同一实现（app.js 用裸 setTimeout）
  win.setTimeout = sandbox.setTimeout;
  win.clearTimeout = sandbox.clearTimeout;
  vm.createContext(sandbox);
  vm.runInContext(appSource, sandbox, { filename: 'app.js' });

  function flush(ms) {
    return new Promise((resolve) => {
      const start = Date.now();
      (function tick() {
        // 触发到期的真实 setTimeout（app.js 里 schedule 用裸 setTimeout）
        const now = Date.now();
        for (const t of timers) {
          if (!t.cleared && t.ms <= 40 && now - start >= t.ms && !t.fired) {
            t.fired = true;
            t.fn();
          }
        }
        if (Date.now() - start >= (ms || 60)) return resolve();
        Promise.resolve().then(() => setImmediateReal(tick));
      })();
    });
  }
  const setImmediateReal = (fn) => setImmediate(fn);

  return {
    doc, byId, calls, pending, listeners,
    flushTimers() {
      for (const t of timers) {
        if (!t.cleared && !t.fired) { t.fired = true; t.fn(); }
      }
    },
    type(text) {
      byId.q.value = text;
      const ev = { isComposing: false };
      byId.q.dispatch('input', ev);
    },
    key(key, extra) {
      const ev = Object.assign({
        key, preventDefault() {}, altKey: false, ctrlKey: false,
        isComposing: false, keyCode: 13, repeat: false
      }, extra || {});
      doc.dispatch('keydown', ev);
    },
    emit(name, payload) {
      if (listeners[name]) listeners[name]({ payload: payload });
    },
    searchCalls() { return calls.filter((c) => c.cmd === 'search'); },
    runCalls() { return calls.filter((c) => c.cmd === 'invoke_hit'); },
    resolveSearch(query, hits) {
      const q = pending[query] && pending[query].shift();
      if (!q) throw new Error('no pending search for ' + JSON.stringify(query));
      q.resolve(hits || []);
    },
    rejectSearch(query, err) {
      const q = pending[query] && pending[query].shift();
      if (!q) throw new Error('no pending search for ' + JSON.stringify(query));
      q.reject(err || new Error('boom'));
    },
    resolveFiles(query, hits) {
      const q = pending['files:' + query] && pending['files:' + query].shift();
      if (!q) throw new Error('no pending search_files for ' + JSON.stringify(query));
      q.resolve(hits || []);
    },
    settle: () => new Promise((r) => setImmediate(r)),
    timers
  };
}

(async function main() {
  console.log('');
  console.log('==> 真实 app.js 集成（最小 DOM/IPC 桩）');

  await okAsync('验收 1：A→B→A 逆序返回及旧错误，只有末次 A 更新列表和状态', async () => {
    const h = makeHarness();
    await h.settle();
    // 首次空查询（默认面板）先落地
    h.resolveSearch('', []);
    await h.settle();
    h.type('appA');
    h.flushTimers(); // 触发首次防抖 → search('appA')
    await h.settle();
    h.type('appB');
    h.flushTimers(); // search('appB')
    await h.settle();
    h.type('appA');
    h.flushTimers(); // 再次 search('appA')
    await h.settle();
    const searches = h.searchCalls().map((c) => c.payload.query);
    assert.deepStrictEqual(searches.slice(-3), ['appA', 'appB', 'appA']);

    // 第二次 appA 先返回；旧的 appA 与 appB 后返回/失败
    const applies = h.pending['appA'].slice();
    const q1 = applies[0], q2 = applies[1];
    q2.resolve([hit('new-A')]);
    await h.settle();
    assert.strictEqual(h.byId.status.textContent, '1 条结果');
    assert.strictEqual(h.byId.results.children.length, 1);
    const row = h.byId.results.children[0];
    assert.strictEqual(row.dataset.kind, 'app', '列表应渲染末次 A 的应用行');

    // 旧 A 返回：不应改列表/状态
    q1.resolve([hit('old-A'), hit('old-A2')]);
    await h.settle();
    assert.strictEqual(h.byId.results.children.length, 1, '旧 A 不应更新列表');
    assert.strictEqual(h.byId.status.textContent, '1 条结果', '旧 A 不应改状态');

    // appB 失败：不应清列表、不应 toast 错误
    h.rejectSearch('appB', new Error('old-failure'));
    await h.settle();
    assert.strictEqual(h.byId.results.children.length, 1, '旧 B 失败不应清列表');
    assert.strictEqual(h.byId.status.textContent, '1 条结果', '旧 B 失败不应改状态');
  });

  await okAsync('验收 2：40ms 内输入后连按回车只打开新目标一次；查询失败不打开路径', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('old');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('old', [hit('target-old')]);
    await h.settle();
    assert.strictEqual(h.runCalls().length, 0);

    // 输入新查询后立刻连按两次回车（仍在 40ms 防抖内）
    h.type('fresh');
    h.key('Enter');
    h.key('Enter');
    await h.settle();
    const searchQ = h.searchCalls().map((c) => c.payload.query).slice(-1)[0];
    assert.strictEqual(searchQ, 'fresh', 'Enter 应跳过防抖立即发起新查询');
    h.resolveSearch('fresh', [hit('target-fresh')]);
    await h.settle();
    const runs = h.runCalls();
    assert.strictEqual(runs.length, 1, '只应执行一次');
    assert.strictEqual(runs[0].payload.hit.id, 'target-fresh', '应执行新目标而不是旧行');

    // 查询失败：不执行、不按路径兜底打开
    h.type('willfail');
    h.key('Enter');
    await h.settle();
    h.rejectSearch('willfail', new Error('search-failed'));
    await h.settle();
    assert.strictEqual(h.runCalls().length, 1, '失败不应触发任何执行');
    assert.strictEqual(h.byId.status.textContent, '搜索失败');
  });

  await okAsync('验收 2b：最新主查询成功且无结果时才保留路径兜底', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('C:/some/path.txt');
    h.key('Enter');
    await h.settle();
    h.resolveSearch('C:/some/path.txt', []);
    await h.settle();
    const runs = h.runCalls();
    assert.strictEqual(runs.length, 1, '无结果且成功时应兜底打开一次');
    assert.strictEqual(runs[0].payload.hit.source, 'path');
  });

  await okAsync('验收 3a：输入法组合确认的 Enter 不启动', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('abc');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('abc', [hit('target-abc')]);
    await h.settle();
    h.byId.q.dispatch('compositionstart', {});
    h.key('Enter', { isComposing: true, keyCode: 229 });
    await h.settle();
    assert.strictEqual(h.runCalls().length, 0, '组合中的 Enter 不应执行');
    h.byId.q.dispatch('compositionend', {});
    h.key('Enter');
    await h.settle();
    assert.strictEqual(h.runCalls().length, 1, '组合结束后 Enter 正常执行');
  });

  await okAsync('验收 3b：挂起后按 Esc 不启动', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('pendingq');
    h.key('Enter'); // 挂起，等待 pendingq 的搜索结果
    await h.settle();
    h.key('Escape');
    await h.settle();
    h.resolveSearch('pendingq', [hit('should-not-run')]);
    await h.settle();
    assert.strictEqual(h.runCalls().length, 0, 'Esc 后挂起执行应被取消');
  });

  await okAsync('验收 3c：文件追加保持当前选中 ID，不改变选择', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('doc');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('doc', [hit('app1'), hit('app2'), hit('app3')]);
    await h.settle();
    // 选中第 3 行（active=2）
    h.key('ArrowDown');
    h.key('ArrowDown');
    await h.settle();
    // 文件检索（180ms 定时器）发出并追加两行
    h.flushTimers();
    await h.settle();
    h.resolveFiles('doc', [hit('file1', { kind: 'file' }), hit('app2')]);
    await h.settle();
    assert.strictEqual(h.byId.results.children.length, 4, '应追加 1 条去重后的文件行');
    assert.strictEqual(h.byId.results.children[2].className.indexOf(' active') >= 0, true,
      '当前选中仍应停在第 3 行（app3）');

    // 输入变化后到达的旧文件结果被忽略：先让 docx 的文件检索在途，再改输入
    h.type('docx');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('docx', [hit('app-x')]);
    await h.settle();
    h.flushTimers();
    await h.settle();
    h.type('other');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('other', [hit('app-o')]);
    await h.settle();
    h.resolveFiles('docx', [hit('stale-file', { kind: 'file' })]);
    await h.settle();
    const ids = h.byId.results.children.map((c) => c.dataset && c.dataset.kind);
    assert.strictEqual(ids.indexOf('file'), -1, '过期文件结果不应进入当前列表');
  });

  await okAsync('验收 3d：插件输出接管后旧行拒绝执行，新行可执行', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('stale');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('stale', [hit('row-a')]);
    await h.settle();
    h.emit('plugin:output', { plugin: 'p', items: [hit('plugin-row', { kind: 'plugin' })] });
    await h.settle();
    assert.strictEqual(h.byId.results.children.length, 1);
    h.key('Enter');
    await h.settle();
    const runs = h.runCalls();
    assert.strictEqual(runs.length, 1);
    assert.strictEqual(runs[0].payload.hit.id, 'plugin-row');
  });

  await okAsync('边界：输入变化后，鼠标点击 / Alt+数字 拒绝旧行', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.type('oldrow');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('oldrow', [hit('stale-row')]);
    await h.settle();
    const row = h.byId.results.children[0];
    assert.ok(row && row.listeners.click && row.listeners.click.length === 1);

    // 输入变化（新代次），新结果尚未返回：旧行仍挂在 DOM 上
    h.type('newrow');
    await h.settle();
    row.dispatch('click', {});
    h.key('1', { altKey: true });
    await h.settle();
    assert.strictEqual(h.runCalls().length, 0, '旧代次的鼠标点击与 Alt+1 都不应执行');
  });

  console.log('');
  if (failures.length) {
    console.log('QUERY CONSISTENCY: ' + failures.length + ' CHECK(S) FAILED');
    for (const f of failures) console.log('  ' + f);
    process.exit(1);
  }
  console.log('QUERY CONSISTENCY: ALL ' + passed + ' CHECKS PASSED');
})();
