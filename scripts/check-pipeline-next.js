// 「下一步」菜单前端回归（spec 2026-12-27-pipeline-next-menu）：
// 用与 check-query-consistency.js 相同的最小 DOM/IPC 桩驱动真实 app.js：
// 1) 插件输出行按 Tab → pipeline_next → 菜单显示来源与接收方；↑↓ 选择、Enter 绑定、Esc 取消并恢复列表；
// 2) 无内容（reason=no_content）不弹菜单，Tab 不拦截；
// 3) 普通搜索行（app/file/window）的 Tab 行为不回归；
// 4) pipeline:changed 事件按 offer_id 关闭菜单并提示（过期 / 释放）。
// 用法：node scripts/check-pipeline-next.js   （非零退出表示有问题）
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
async function okAsync(name, fn) {
  try {
    await fn();
    passed++;
    console.log('  ok  ' + name);
  } catch (e) {
    failures.push(name + ': ' + (e && e.stack ? e.stack.split('\n').slice(0, 2).join(' | ') : e));
    console.log('  FAIL ' + name + ': ' + (e && e.message ? e.message : e));
  }
}

function makeDom() {
  function matches(node, sel) {
    const s = sel.trim();
    if (s === '[data-index]') return node.dataset.index !== undefined;
    const di = /^\[data-index="(\d+)"\]$/.exec(s);
    if (di) return String(node.dataset.index) === di[1];
    if (s === '.tile') return node.className.split(/\s+/).includes('tile');
    if (s === '.row-file') return node.className.split(/\s+/).includes('row-file');
    if (s === '.avatar') return node.className.split(/\s+/).includes('avatar');
    if (s === '.section-clear') return node.className.split(/\s+/).includes('section-clear');
    if (s === '.tile-remove') return node.className.split(/\s+/).includes('tile-remove');
    const classSel = /^\.([a-z0-9-]+)$/i.exec(s);
    if (classSel) return node.className.split(/\s+/).includes(classSel[1]);
    const tagged = /^\[data-index="(\d+)"\]\s+(.+)$/.exec(s);
    if (tagged) return false;
    return false;
  }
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
  const { doc, byId } = makeDom();
  const calls = [];
  const listeners = {};
  const pending = {};
  const timers = [];
  let pipelineState = null;
  let pipelineNext = { offer: null, reason: 'no_content' };
  let resultActions = { file: [], window: [], app: [] };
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
      if (cmd === 'pipeline_state') return Promise.resolve(pipelineState);
      if (cmd === 'pipeline_next') return Promise.resolve(pipelineNext);
      if (cmd === 'pipeline_bind') {
        return Promise.resolve({ offer_id: payload.offer_id, receiver: payload.receiver, delivered: false, launched: true, message: '已唤起 ' + payload.receiver });
      }
      if (cmd === 'pipeline_cancel') return Promise.resolve(payload.offer_id);
      if (cmd === 'result_actions') return Promise.resolve(resultActions[payload && payload.target] || []);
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
    console
  };
  sandbox.globalThis = sandbox;
  win.setTimeout = sandbox.setTimeout;
  win.clearTimeout = sandbox.clearTimeout;
  vm.createContext(sandbox);
  vm.runInContext(appSource, sandbox, { filename: 'app.js' });

  return {
    doc, byId, calls, listeners, pending,
    // 与真实宿主一致：状态变化通过 pipeline:changed 推给主窗口（前端据此刷新）
    setPipelineState(st) {
      pipelineState = st;
      if (listeners['pipeline:changed']) {
        listeners['pipeline:changed']({ payload: { event: 'offer', offer_id: st && st.offer_id, reason: null, state: st } });
      }
    },
    setPipelineNext(p) { pipelineNext = p; },
    setResultActions(kind, list) { resultActions[kind] = list; },
    flushTimers() {
      for (const t of timers) {
        if (!t.cleared && !t.fired) { t.fired = true; t.fn(); }
      }
    },
    type(text) {
      byId.q.value = text;
      byId.q.dispatch('input', { isComposing: false });
    },
    key(key, extra) {
      let prevented = false;
      const ev = Object.assign({
        key, preventDefault() { prevented = true; }, altKey: false, ctrlKey: false,
        isComposing: false, keyCode: 13, repeat: false
      }, extra || {});
      doc.dispatch('keydown', ev);
      return { prevented };
    },
    emit(name, payload) {
      if (listeners[name]) listeners[name]({ payload: payload });
    },
    callsOf(cmd) { return calls.filter((c) => c.cmd === cmd); },
    resolveSearch(query, hits) {
      const q = pending[query] && pending[query].shift();
      if (!q) throw new Error('no pending search for ' + JSON.stringify(query));
      q.resolve(hits || []);
    },
    settle: () => new Promise((r) => setImmediate(r)),
    menus() {
      return (doc.body.children || []).filter((c) => c.className.split(/\s+/).includes('file-menu'));
    }
  };
}

function outputHit(id, plugin) {
  return {
    kind: 'output', id: 'plugin-output:' + plugin + ':0', title: '识别结果', subtitle: '',
    score: 900, reason: 'plugin_output', icon: null, group: null,
    source: 'plugin:' + plugin, payload: { type: 'copy_text', text: '识别结果', echo: { offerId: ({r1:7,r2:9,r3:3,r4:1,r5:5,r6:11})[id] } }
  };
}
function searchHit(id, extra) {
  return Object.assign({
    kind: 'app', id: id, title: id, subtitle: '', score: 1, reason: '',
    icon: null, group: null, source: 'start_menu', payload: { type: 'launch', target: { kind: 'exe', path: id } }
  }, extra || {});
}

(async function main() {
  console.log('');
  console.log('==> 「下一步」菜单（真实 app.js + 最小 DOM/IPC 桩）');

  await okAsync('插件输出行按 Tab 打开菜单：显示来源与接收方，Esc 取消按 ID 并恢复列表', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState({
      offer_id: 7, from: 'ocr', from_name: 'OCR 文字识别', kind: 'text', label: '识别结果',
      bytes: 12, age_secs: 0, remaining_secs: 60, ttl_secs: 60, bound_to: null, launched: false,
      receivers: [
        { plugin: 'translate', name: '翻译', accepts: ['text'] },
        { plugin: 'ai-chat', name: 'AI 对话', accepts: ['text'] }
      ]
    });
    h.setPipelineNext({
      reason: 'ok',
      offer: {
        offer_id: 7, from: 'ocr', from_name: 'OCR 文字识别', kind: 'text', label: '识别结果',
        bytes: 12, age_secs: 0, remaining_secs: 60, ttl_secs: 60, bound_to: null, launched: false,
        receivers: [
          { plugin: 'translate', name: '翻译', accepts: ['text'] },
          { plugin: 'ai-chat', name: 'AI 对话', accepts: ['text'] }
        ]
      }
    });
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r1', 'ocr')] });
    await h.settle();
    // 输出行上按 Tab：请求 pipeline_next(plugin=ocr)，不拦截普通行为以外的东西
    const k = h.key('Tab');
    await h.settle();
    assert.strictEqual(k.prevented, true, '有内容时 Tab 应被拦截');
    const next = h.callsOf('pipeline_next');
    assert.strictEqual(next.length, 1);
    assert.strictEqual(next[0].payload.plugin, 'ocr', '只查询本来源插件的引用');
    const menus = h.menus();
    assert.strictEqual(menus.length, 1, '应弹出「下一步」菜单');
    const items = menus[0].children;
    assert.ok(items.length >= 3, '来源说明 + 2 个接收方');
    assert.ok(items[0].textContent.indexOf('OCR 文字识别') >= 0, '显示来源: ' + items[0].textContent);
    assert.ok(items[1].textContent.indexOf('翻译') >= 0, '显示接收方: ' + items[1].textContent);
    // ↑↓ 选择：从第 1 项（translate）移到第 2 项（ai-chat）
    const down = h.key('ArrowDown');
    assert.strictEqual(down.prevented, true, '菜单打开时 ↑↓ 被菜单接管');
    // Esc 取消：按 offer_id 取消，不绑定，并恢复来源结果
    const esc = h.key('Escape');
    await h.settle();
    assert.strictEqual(esc.prevented, true);
    assert.strictEqual(h.callsOf('pipeline_bind').length, 0, 'Esc 不投递');
    const cancels = h.callsOf('pipeline_cancel');
    assert.strictEqual(cancels.length, 1, 'Esc 应调用 pipeline_cancel');
    assert.strictEqual(cancels[0].payload.offer_id, 7, '取消按 ID 生效');
    assert.strictEqual(h.menus().length, 0, '菜单应关闭');
    assert.strictEqual(h.byId.results.children.length, 1, '来源结果应恢复');
    assert.strictEqual(h.byId.results.children[0].dataset.kind, 'output');
  });

  await okAsync('Enter 确认：绑定选定接收方（↑↓ 选到第二个），不发送正文', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState({ offer_id: 9, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }] });
    h.setPipelineNext({
      reason: 'ok',
      offer: {
        offer_id: 9, from: 'ocr', from_name: 'OCR', kind: 'text', label: '',
        bytes: 3, receivers: [
          { plugin: 'translate', name: '翻译', accepts: ['text'] },
          { plugin: 'ai-chat', name: 'AI 对话', accepts: ['text'] }
        ]
      }
    });
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r2', 'ocr')] });
    await h.settle();
    h.key('Tab');
    await h.settle();
    h.key('ArrowDown');
    const enter = h.key('Enter');
    await h.settle();
    assert.strictEqual(enter.prevented, true);
    const binds = h.callsOf('pipeline_bind');
    assert.strictEqual(binds.length, 1, 'Enter 只绑定一次');
    assert.strictEqual(Object.keys(binds[0].payload).sort().join(','), 'offer_id,receiver', '绑定载荷只含引用 ID 与接收方，不含正文');
    assert.strictEqual(binds[0].payload.offer_id, 9);
    assert.strictEqual(binds[0].payload.receiver, 'ai-chat', '应确认当前高亮项（第二项）');
    assert.strictEqual(h.callsOf('pipeline_cancel').length, 0, '确认后不取消引用');
    assert.strictEqual(h.menus().length, 0);
  });

  await okAsync('点击接收方也确认；点击菜单外只收起、不取消引用', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState({ offer_id: 3, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }] });
    h.setPipelineNext({
      reason: 'ok',
      offer: {
        offer_id: 3, from: 'ocr', from_name: 'OCR', kind: 'text', label: '', bytes: 1,
        receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }]
      }
    });
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r3', 'ocr')] });
    await h.settle();
    h.key('Tab');
    await h.settle();
    const menu = h.menus()[0];
    // 点空白（不点击菜单）：只收起
    h.doc.dispatch('mousedown', { target: { notMenu: true } });
    await h.settle();
    assert.strictEqual(h.menus().length, 0);
    assert.strictEqual(h.callsOf('pipeline_cancel').length, 0, '点空白不取消引用');
    // 再次按 Tab 打开并点击第一个接收方
    h.key('Tab');
    await h.settle();
    const menu2 = h.menus()[0];
    let stopped = false;
    menu2.children[1].dispatch('click', { stopPropagation() { stopped = true; } });
    await h.settle();
    assert.strictEqual(stopped, true);
    const binds = h.callsOf('pipeline_bind');
    assert.strictEqual(binds.length, 1, '点击接收方确认');
    assert.strictEqual(binds[0].payload.receiver, 'translate');
    assert.strictEqual(binds[0].payload.offer_id, 3);
  });

  await okAsync('反例：无内容时 Tab 不弹菜单、不拦截', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState(null);
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r4', 'ocr')] });
    await h.settle();
    const k = h.key('Tab');
    await h.settle();
    assert.strictEqual(k.prevented, false, '无内容时不得拦截 Tab');
    assert.strictEqual(h.menus().length, 0, '无内容不弹菜单');
    assert.strictEqual(h.callsOf('pipeline_next').length, 0);
    // 有状态但宿主回 no_content：也不弹菜单（且恢复列表）
    h.setPipelineState({ offer_id: 1, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [] });
    h.setPipelineNext({ offer: null, reason: 'no_content' });
    h.key('Tab');
    await h.settle();
    assert.strictEqual(h.menus().length, 0, '宿主回 no_content 不弹菜单');
    assert.strictEqual(h.callsOf('pipeline_next').length, 1);
  });

  await okAsync('OCR 主动展开，旧行不可领取同插件新内容', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    const a = { offer_id: 7, from: 'ocr', receivers: [{plugin:'translate', name:'翻译'}] };
    h.setPipelineState(a);
    h.setPipelineNext({reason:'ok', offer:a});
    const row = outputHit('r1','ocr');
    row.payload.echo.openNext = true;
    h.emit('plugin:output',{plugin:'ocr', items:[row]});
    await h.settle();
    assert.strictEqual(h.menus().length, 1);
    const b = Object.assign({}, a, {offer_id:8});
    h.setPipelineState(b);
    h.setPipelineNext({reason:'ok', offer:b});
    h.key('Tab');
    await h.settle();
    assert.strictEqual(h.menus().length, 0);
    assert.strictEqual(h.callsOf('pipeline_bind').length, 0);
  });

  await okAsync('无候选时菜单说明原因（没有已启用且接受该类型的插件）', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState({ offer_id: 5, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [] });
    h.setPipelineNext({
      reason: 'no_receivers',
      offer: { offer_id: 5, from: 'ocr', from_name: 'OCR', kind: 'text', label: '', bytes: 4, receivers: [] }
    });
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r5', 'ocr')] });
    await h.settle();
    h.key('Tab');
    await h.settle();
    const menu = h.menus()[0];
    assert.ok(menu, '应弹出说明菜单');
    assert.strictEqual(menu.children.length, 1, '只有说明项，没有可选项');
    assert.ok(menu.children[0].textContent.indexOf('没有已启用且接受该类型的插件') >= 0, menu.children[0].textContent);
    // 此时 Enter 不绑定
    const enter = h.key('Enter');
    await h.settle();
    assert.strictEqual(enter.prevented, true, '说明菜单打开时 Enter 不穿透');
    assert.strictEqual(h.callsOf('pipeline_bind').length, 0);
  });

  await okAsync('pipeline:changed 事件：按 offer_id 关闭菜单并提示；其他 ID 的事件不影响', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setPipelineState({ offer_id: 11, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }] });
    h.setPipelineNext({
      reason: 'ok',
      offer: { offer_id: 11, from: 'ocr', from_name: 'OCR', kind: 'text', label: '', bytes: 2, receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }] }
    });
    h.emit('plugin:output', { plugin: 'ocr', items: [outputHit('r6', 'ocr')] });
    await h.settle();
    h.key('Tab');
    await h.settle();
    assert.strictEqual(h.menus().length, 1);
    // 别的引用的过期事件：不动本菜单
    h.emit('pipeline:changed', { event: 'expire', offer_id: 99, reason: null, state: null });
    await h.settle();
    assert.strictEqual(h.menus().length, 1, '不同 offer_id 的事件不得关闭本菜单');
    // 本引用的过期事件：关闭菜单、恢复列表、提示
    h.emit('pipeline:changed', { event: 'expire', offer_id: 11, reason: null, state: null });
    await h.settle();
    assert.strictEqual(h.menus().length, 0, '本引用过期应关闭菜单');
    assert.ok(h.byId.toast.textContent.indexOf('过期') >= 0, '应提示过期: ' + h.byId.toast.textContent);
    assert.strictEqual(h.byId.results.children.length, 1, '来源结果应恢复');
  });

  await okAsync('回归：普通搜索行（app / window）的 Tab 菜单行为不变；文件行仍打开文件菜单', async () => {
    const h = makeHarness();
    await h.settle();
    h.resolveSearch('', []);
    await h.settle();
    h.setResultActions('app', [{ id: 'app.launch', title: '打开', source: { kind: 'builtin' } }]);
    h.setResultActions('window', [{ id: 'window.focus', title: '切换', source: { kind: 'builtin' } }]);
    h.setResultActions('file', [{ id: 'file.open', title: '打开' }]);
    // 即使宿主有「下一步」状态，普通应用行按 Tab 仍走原来的动作菜单
    h.setPipelineState({ offer_id: 20, from: 'ocr', from_name: 'OCR', kind: 'text', receivers: [{ plugin: 'translate', name: '翻译', accepts: ['text'] }] });
    h.type('app');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('app', [searchHit('app-a', { kind: 'app' })]);
    await h.settle();
    const k1 = h.key('Tab');
    await h.settle();
    assert.strictEqual(k1.prevented, true, '应用行 Tab 仍被拦截');
    assert.strictEqual(h.callsOf('pipeline_next').length, 0, '应用行不触发「下一步」');
    assert.ok(h.callsOf('result_actions').some((c) => c.payload.target === 'app'), '应用行仍调 result_actions(app)');
    h.key('Escape');
    await h.settle();
    // 窗口行
    h.type('win');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('win', [searchHit('win-a', { kind: 'window', payload: { type: 'focus_window', pid: 1, hwnd: 2 } })]);
    await h.settle();
    const k2 = h.key('Tab');
    await h.settle();
    assert.strictEqual(k2.prevented, true);
    assert.ok(h.callsOf('result_actions').some((c) => c.payload && c.payload.target === 'window'), '窗口行仍调 result_actions(window)');
    h.key('Escape');
    await h.settle();
    // 文件行
    h.type('file');
    h.flushTimers();
    await h.settle();
    h.resolveSearch('file', [searchHit('f-a', { kind: 'file', payload: { type: 'open', path: 'C:/tmp/a.txt' } })]);
    await h.settle();
    const k3 = h.key('Tab');
    await h.settle();
    assert.strictEqual(k3.prevented, true);
    assert.ok(h.callsOf('result_actions').some((c) => c.payload && c.payload.target === 'file'), '文件行仍调 result_actions(file)');
    assert.strictEqual(h.callsOf('pipeline_next').length, 0, '文件行不触发「下一步」');
  });

  console.log('');
  if (failures.length) {
    console.log('PIPELINE NEXT: ' + failures.length + ' CHECK(S) FAILED');
    for (const f of failures) console.log('  ' + f);
    process.exit(1);
  }
  console.log('PIPELINE NEXT: ALL ' + passed + ' CHECKS PASSED');
})();
