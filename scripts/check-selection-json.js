// 选中即处理 · JSON 格式化/压缩的前端回归（spec 2026-12-27-selection-json）。
//
// 用最小 DOM/IPC 桩驱动真实 frontend/actions.js：
// 1) 完整 JSON 的选区 → 渲染出格式化 / 压缩两项，键盘与可见列表共用同一份；
// 2) 选择格式化 → actions_run(copy:false) 出纯文本预览（textContent），列表隐藏；
// 3) 预览态 Enter → actions_run(copy:true) 复制并提示，预览保留；复制失败保留预览可重试；
// 4) 预览态 Esc → 回到动作列表（不退出窗口）；再按 Esc 才 hide_actions；
// 5) 反例：处理失败（残缺 JSON 等）只显示原因、不出预览；普通文本选区不出现 JSON 动作；
//    未知动作 id 不会进入键盘执行列表。
// 用法：node scripts/check-selection-json.js   （非零退出表示有问题）
'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const root = path.join(__dirname, '..');
const source = fs.readFileSync(path.join(root, 'frontend', 'actions.js'), 'utf8');

let passed = 0;
const failures = [];
function ok(name, cond, extra) {
  if (cond) {
    passed++;
    console.log('  ok  ' + name);
  } else {
    failures.push(name + (extra ? ': ' + extra : ''));
    console.log('  FAIL ' + name + (extra ? ': ' + extra : ''));
  }
}

function makeDom() {
  function el(tag, id) {
    const node = {
      tagName: String(tag).toUpperCase(),
      id: id || '',
      children: [],
      parentNode: null,
      className: '',
      hidden: false,
      listeners: {},
      _text: '',
      _html: '',
      addEventListener(type, fn) { (node.listeners[type] = node.listeners[type] || []).push(fn); },
      appendChild(child) { child.parentNode = node; node.children.push(child); return child; },
      remove() {},
      dispatch(type, ev) { for (const fn of (node.listeners[type] || []).slice()) fn(ev || {}); }
    };
    Object.defineProperty(node, 'textContent', {
      get() { return node._text; },
      set(v) { node._text = String(v); }
    });
    Object.defineProperty(node, 'innerHTML', {
      get() { return node._html; },
      set(v) { node._html = String(v); node.children = []; }
    });
    return node;
  }
  const byId = {};
  ['text', 'empty', 'list', 'status', 'previewWrap', 'preview', 'previewHint', 'previewLabel', 'close']
    .forEach((id) => { byId[id] = el('div', id); });
  const docListeners = {};
  const doc = {
    getElementById(id) { return byId[id] || null; },
    createElement(tag) { return el(tag); },
    addEventListener(type, fn) { (docListeners[type] = docListeners[type] || []).push(fn); },
    dispatch(type, ev) { for (const fn of (docListeners[type] || []).slice()) fn(ev || {}); }
  };
  return { doc, byId };
}

function makeHarness(opts) {
  const { doc, byId } = makeDom();
  const calls = [];
  const eventHandlers = {};
  const windowListeners = {};
  let actionsData = opts.actionsData;
  const answers = opts.answers || {};
  let hideCount = 0;
  let copyCount = 0;

  function respond(cmd, payload) {
    if (cmd === 'actions_data') return Promise.resolve(actionsData);
    if (cmd === 'hide_actions') { hideCount++; return Promise.resolve(null); }
    if (cmd === 'plugin:event|listen') return Promise.resolve(null);
    if (cmd === 'actions_run') {
      const action = payload && payload.action;
      if (payload && payload.copy === true) {
        if (answers.copy) {
          const r = answers.copy(action, copyCount);
          copyCount++;
          return r instanceof Error ? Promise.reject(r) : Promise.resolve(r);
        }
        return Promise.resolve('已复制到剪贴板');
      }
      if (answers.preview) {
        const r = answers.preview(action);
        return r instanceof Error ? Promise.reject(r) : Promise.resolve(r);
      }
      return Promise.resolve('{"a": 1}');
    }
    return Promise.resolve(null);
  }

  const internals = {
    invoke(cmd, payload) {
      calls.push({ cmd, payload });
      return respond(cmd, payload || {});
    },
    transformCallback(fn) {
      const id = Object.keys(eventHandlers).length + 1;
      eventHandlers[id] = fn;
      return id;
    }
  };
  const sandbox = {
    window: {
      __TAURI_INTERNALS__: internals,
      eftoI18n: { t: (k) => k },
      addEventListener(type, fn) { (windowListeners[type] = windowListeners[type] || []).push(fn); }
    },
    document: doc,
    console,
    Promise,
    setTimeout,
    clearTimeout
  };
  sandbox.window.window = sandbox.window;
  vm.createContext(sandbox);
  vm.runInContext(source, sandbox, { filename: 'actions.js' });

  function emit(name, payload) {
    for (const id of Object.keys(eventHandlers)) eventHandlers[id]({ payload });
  }
  function key(k, extra) {
    doc.dispatch('keydown', Object.assign({ key: k, preventDefault() {} }, extra || {}));
  }
  return {
    doc, byId, calls, emit, key,
    get hideCount() { return hideCount; },
    get copyCount() { return copyCount; },
    setData(d) { actionsData = d; }
  };
}

async function tick() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  await new Promise((r) => setTimeout(r, 0));
}

const JSON_IDS = ['copy', 'paste', 'web', 'json.pretty', 'json.compact'];
const JSON_TEXT = '{"a":1,"b":[1,2]}';

async function main() {
  // 1) 渲染与键盘共用同一份可见动作列表；未知 id 不进入列表
  {
    const h = makeHarness({ actionsData: { text: JSON_TEXT, ids: JSON_IDS.concat(['nope.unknown']), context_id: 7 } });
    await tick();
    const items = h.byId.list.children;
    ok('JSON 选区渲染出格式化 / 压缩两项', items.length === 5
      && items.some((li) => li.children[0].textContent === 'actions.json.pretty')
      && items.some((li) => li.children[0].textContent === 'actions.json.compact'), 'rendered=' + items.length);
    ok('未知动作 id 被过滤（不在可见列表里）', !items.some((li) => li.children[0].textContent === 'nope.unknown'));
    ok('初始不显示预览、列表可见', h.byId.previewWrap.hidden === true && h.byId.list.hidden === false);
    h.doc.dispatch('keydown', { key: 'Enter', preventDefault() {} });
    await tick();
    const run = h.calls.filter((c) => c.cmd === 'actions_run');
    ok('Enter 执行可见列表的首项（copy），而不是被过滤掉的未知 id', run.length === 1 && run[0].payload.action === 'copy' && run[0].payload.context_id === 7,
      JSON.stringify(run.map((c) => c.payload)));
  }

  // 2) 选择格式化 → 预览（纯文本）；列表隐藏；不发 copy
  {
    const h = makeHarness({
      actionsData: { text: JSON_TEXT, ids: JSON_IDS, context_id: 7 },
      answers: { preview: () => '{\n  "a": 1,\n  "b": [\n    1,\n    2\n  ]\n}' }
    });
    await tick();
    const prettyLi = h.byId.list.children.find((li) => li.children[0].textContent === 'actions.json.pretty');
    ok('点击格式化进入预览前：列表项可点击', !!prettyLi && typeof prettyLi.listeners.click[0] === 'function');
    prettyLi.dispatch('click', {});
    await tick();
    const run = h.calls.filter((c) => c.calls || c.cmd === 'actions_run');
    ok('预览请求带 copy:false 与 context_id', run.length === 1 && run[0].payload.copy === false && run[0].payload.context_id === 7,
      JSON.stringify(run.map((c) => c.payload)));
    ok('预览以纯文本展示（textContent 含缩进 JSON）', h.byId.preview.hidden === false
      && h.byId.preview.textContent.indexOf('\n  "a": 1') >= 0, JSON.stringify(h.byId.preview.textContent));
    ok('预览区显示、动作列表隐藏', h.byId.previewWrap.hidden === false && h.byId.list.hidden === true);
    ok('仅预览不写剪贴板', h.copyCount === 0);
    ok('不自动关闭窗口', h.hideCount === 0);

    // 3) 预览态 Enter → 宿主重新计算并复制；预览保留
    h.key('Enter');
    await tick();
    const copies = h.calls.filter((c) => c.cmd === 'actions_run' && c.payload.copy === true);
    ok('预览态 Enter 发 copy:true（同一动作与 context_id）', copies.length === 1
      && copies[0].payload.action === 'json.pretty' && copies[0].payload.context_id === 7, JSON.stringify(copies.map((c) => c.payload)));
    ok('复制成功提示，预览保留', h.byId.status.textContent === '已复制到剪贴板'
      && h.byId.preview.hidden === false && h.byId.previewWrap.hidden === false, h.byId.status.textContent);
    ok('预览态不自动 hide_actions', h.hideCount === 0);

    // 4) 预览态 Esc → 回动作列表（不 hide）；再按 Esc 才 hide
    h.key('Escape');
    await tick();
    ok('Esc 回到动作列表：预览隐藏、列表恢复', h.byId.previewWrap.hidden === true
      && h.byId.preview.hidden === true && h.byId.list.hidden === false);
    ok('回列表不退出窗口（不 hide_actions）', h.hideCount === 0);
    h.key('Escape');
    await tick();
    ok('再次 Esc 退出窗口（hide_actions）', h.hideCount === 1, 'hideCount=' + h.hideCount);
  }

  // 3b) 复制失败：保留预览并可再次 Enter 重试
  {
    let fail = true;
    const h = makeHarness({
      actionsData: { text: JSON_TEXT, ids: JSON_IDS, context_id: 3 },
      answers: {
        preview: () => '[1,2]'.replace('[', '[\n  ').replace(']', '\n]').replace(',', ',\n  '),
        copy: () => (fail ? new Error('剪贴板不可用') : '已复制到剪贴板')
      }
    });
    await tick();
    h.key('Enter'); // 首项是 copy，先切换成压缩：直接点压缩项
    await tick();
    // 重新加载后点压缩
    h.emit('actions:show', null);
    await tick();
    const compactLi = h.byId.list.children.find((li) => li.children[0].textContent === 'actions.json.compact');
    compactLi.dispatch('click', {});
    await tick();
    ok('进入压缩预览', h.byId.preview.hidden === false && h.byId.list.hidden === true);
    h.key('Enter');
    await tick();
    ok('复制失败：显示原因且保留预览可重试', h.byId.status.textContent.indexOf('剪贴板不可用') >= 0
      && h.byId.preview.hidden === false && h.byId.previewWrap.hidden === false, h.byId.status.textContent);
    fail = false;
    h.key('Enter');
    await tick();
    ok('重试 Enter 复制成功，预览仍保留', h.byId.status.textContent === '已复制到剪贴板'
      && h.byId.preview.hidden === false);
  }

  // 4b) 处理失败（残缺 JSON / 过期会话）：只显示原因、不出预览
  {
    const h = makeHarness({
      actionsData: { text: '{"a":1', ids: JSON_IDS, context_id: 1 },
      answers: { preview: () => new Error('不是合法的完整 JSON：缺少 \'}\'') }
    });
    await tick();
    const prettyLi = h.byId.list.children.find((li) => li.children[0].textContent === 'actions.json.pretty');
    prettyLi.dispatch('click', {});
    await tick();
    ok('处理失败：显示拒绝原因、不进入预览', h.byId.status.textContent.indexOf('不是合法的完整 JSON') >= 0
      && h.byId.previewWrap.hidden === true && h.byId.list.hidden === false, h.byId.status.textContent);
  }

  // 5) 反例：普通文本选区不出现 JSON 动作；Enter 仍是原行为
  {
    const h = makeHarness({ actionsData: { text: 'hello world', ids: ['copy', 'paste', 'web'], context_id: 5 } });
    await tick();
    const items = h.byId.list.children;
    ok('普通文本选区不出现 JSON 动作', items.length === 3
      && !items.some((li) => String(li.children[0].textContent).indexOf('json.') === 0));
    h.key('Enter');
    await tick();
    const run = h.calls.filter((c) => c.cmd === 'actions_run');
    ok('普通文本 Enter 仍执行 copy（原行为不变）', run.length === 1 && run[0].payload.action === 'copy'
      && run[0].payload.copy === undefined, JSON.stringify(run.map((c) => c.payload)));
  }

  // 6) 空选区：渲染空列表、不显示预览
  {
    const h = makeHarness({ actionsData: { text: '', ids: [], context_id: 0 } });
    await tick();
    ok('空选区：列表为空且不出现 JSON 预览', h.byId.list.children.length === 0 && h.byId.previewWrap.hidden === true);
  }

  console.log('\n' + (failures.length ? 'FAILED: ' + failures.length : 'SELECTION JSON: ALL ' + passed + ' CHECKS PASSED'));
  process.exit(failures.length ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
