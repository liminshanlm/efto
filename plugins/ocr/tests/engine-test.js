'use strict';

// 主进程接线测试：用假 efto 对象加载 main.js，验证引擎默认值、kv 存储、
// 未配解释器不静默走模型、local 分支、公式拦截、表格输出与 busy 互斥。

const assert = require('assert');
const path = require('path');

const MAIN = path.resolve(__dirname, '..', 'main.js');

function delay(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function createHarness(opts) {
  opts = opts || {};
  const kv = Object.assign({}, opts.kv || {});
  const states = [];
  const logs = [];
  const errors = [];
  const chatCalls = [];
  const runCalls = [];
  let enterCb = null;
  let mainMsgCb = null;
  let ocrCount = 0;
  let warmupDelay = opts.warmupDelay || 2;
  let ocrDelay = opts.ocrDelay || 2;
  let ocrItems = opts.ocrItems || [{ box: { x: 1, y: 1, w: 10, h: 10 }, text: 'hi', score: 0.9 }];
  let failOcr = null;

  function runtimeRun(runtime, runOpts) {
    runCalls.push({ runtime, opts: runOpts });
    if (!runOpts.args) {
      if (opts.nodeOk && runtime === 'node') {
        return Promise.resolve({ ok: true, code: 0, stdout: 'ok', stderr: '' });
      }
      if (opts.pythonOk && runtime === 'python') {
        return Promise.resolve({ ok: true, code: 0, stdout: 'ok', stderr: '' });
      }
      return Promise.reject(new Error('未配置 ' + runtime + ' 解释器'));
    }
    const job = JSON.parse(runOpts.args[0]);
    if (job.op === 'warmup') {
      return delay(warmupDelay).then(() => ({
        ok: true, code: 0, stderr: '',
        stdout: JSON.stringify({ ok: true, runtime: runtime, warmupMs: 3 }) + '\n',
      }));
    }
    if (job.op === 'ocr') {
      ocrCount++;
      return delay(ocrDelay).then(() => {
        if (failOcr) return { ok: true, code: 0, stderr: '', stdout: JSON.stringify(failOcr) + '\n' };
        return {
          ok: true, code: 0, stderr: '',
          stdout: JSON.stringify({ ok: true, runtime: runtime, items: ocrItems, elapsedMs: 2 }) + '\n',
        };
      });
    }
    if (job.op === 'save') {
      return Promise.resolve({
        ok: true, code: 0, stderr: '',
        stdout: JSON.stringify({ ok: true, path: job.outPath }) + '\n',
      });
    }
    return Promise.resolve({ ok: true, code: 0, stdout: '{}\n', stderr: '' });
  }

  const api = {
    kv: {
      get: (k) => (Object.prototype.hasOwnProperty.call(kv, k) ? kv[k] : null),
      set: (k, v) => { kv[k] = v; return true; },
    },
    node: { run: (o) => runtimeRun('node', o) },
    python: { run: (o) => runtimeRun('python', o) },
    ai: {
      models: () => opts.models || { default: 'm1', models: [{ id: 'm1', name: 'test-model' }] },
      chat: (o) => {
        chatCalls.push(o);
        if (opts.chatError) return Promise.reject(opts.chatError);
        return Promise.resolve({ content: ' online-ok ' });
      },
    },
    ipcMessage: (name, data) => {
      if (name === 'state') states.push(JSON.parse(JSON.stringify(data)));
      return Promise.resolve();
    },
    imagePreview: () => 'data:image/png;base64,AA==',
    pasteImage: () => '',
    copyText: () => true,
    getPathByName: () => 'C:/downloads',
    shellShowItemInFolder: () => true,
    openExternal: () => true,
    showUI: () => Promise.resolve({ ok: true }),
    onPluginEnter: (cb) => { enterCb = cb; return cb; },
    onMainMessage: (cb) => { mainMsgCb = cb; return cb; },
    onUiClosed: (cb) => cb,
  };

  const origLog = console.log;
  const origErr = console.error;
  console.log = (...a) => logs.push(a.join(' '));
  console.error = (...a) => errors.push(a.join(' '));

  global.efto = api;
  delete require.cache[require.resolve(MAIN)];
  require(MAIN);

  return {
    api,
    kv,
    states,
    logs,
    errors,
    chatCalls,
    runCalls,
    get state() { return states[states.length - 1]; },
    get ocrCount() { return ocrCount; },
    set ocrItems(v) { ocrItems = v; },
    set ocrDelay(v) { ocrDelay = v; },
    set failOcr(v) { failOcr = v; },
    enter(payload) { enterCb({ code: 'ocr', payload: payload || '' }); },
    send(name, data) { mainMsgCb({ name, data: data || {} }); },
    restore() { console.log = origLog; console.error = origErr; },
  };
}

async function scenarioNoRuntime() {
  const h = createHarness({});
  try {
    h.enter('');
    await delay(40);
    assert.strictEqual(h.state.localAvailable, false);
    assert.strictEqual(h.state.localRuntime, '');
    assert.strictEqual(h.state.engineMode, 'model');
    assert.strictEqual(h.state.engine, 'model');
    assert.strictEqual(h.state.engineHint, '离线识别不可用（需在 设置 → 运行时 配置 Node 或 Python）');

    // 尝试切 local 必须被拒绝且不写 kv
    h.send('set-engine', { engine: 'local' });
    await delay(10);
    assert.strictEqual(h.kv['ocr.engine'], undefined);
    assert.ok(h.state.error.indexOf('设置 → 运行时') >= 0);

    // model 照常可用，且没有静默走本地
    h.send('pick-image', { path: 'a.png', mode: 'text' });
    await delay(30);
    assert.strictEqual(h.chatCalls.length, 1);
    assert.strictEqual(h.state.result, 'online-ok');
    assert.strictEqual(h.ocrCount, 0);
    assert.ok(!h.runCalls.some((c) => c.opts.args), '未配置时不应调用任何推理脚本');
    // 等 onPluginEnter 里 120ms 的补推跑完，避免它在下个场景触发时写进新状态的全局 efto
    await delay(140);
  } finally {
    h.restore();
  }
}

async function scenarioLocalAndTableAndBusy() {
  const h = createHarness({ nodeOk: true, warmupDelay: 6 });
  try {
    h.enter('文字 a.png');
    await delay(50);
    assert.strictEqual(h.state.engineMode, 'local');
    assert.strictEqual(h.state.engine, 'local');
    assert.strictEqual(h.state.localRuntime, 'node');
    assert.strictEqual(h.state.result, 'hi');
    assert.strictEqual(h.chatCalls.length, 0);
    assert.ok(h.state.status.indexOf('离线') >= 0);
    assert.ok(h.state.status.indexOf('冷启动') >= 0);
    assert.ok(h.state.warmupMs > 0);
    assert.ok(h.logs.some((l) => l.indexOf('离线冷启动：') >= 0));

    // 切 model 并实际走在线路径
    h.send('set-engine', { engine: 'model' });
    await delay(10);
    assert.strictEqual(h.kv['ocr.engine'], 'model');
    assert.strictEqual(h.state.engine, 'model');
    h.send('pick-image', { path: 'b.png', mode: 'text' });
    await delay(20);
    assert.strictEqual(h.chatCalls.length, 1);
    assert.strictEqual(h.state.result, 'online-ok');

    // 切回 local，公式模式必须明确拒绝而非调模型
    h.send('set-engine', { engine: 'local' });
    await delay(10);
    assert.strictEqual(h.kv['ocr.engine'], 'local');
    h.send('pick-image', { path: 'f.png', mode: 'formula' });
    await delay(20);
    assert.ok(h.state.error.indexOf('公式识别需要模型') >= 0);
    assert.strictEqual(h.chatCalls.length, 1);

    // 表格模式：TSV 输出
    h.ocrItems = [
      { box: { x: 20, y: 20, w: 40, h: 20 }, text: 'A', score: 0.9 },
      { box: { x: 120, y: 20, w: 40, h: 20 }, text: 'B', score: 0.9 },
      { box: { x: 20, y: 70, w: 40, h: 20 }, text: '1', score: 0.9 },
      { box: { x: 120, y: 70, w: 40, h: 20 }, text: '2', score: 0.9 },
    ];
    h.send('pick-image', { path: 't.png', mode: 'table' });
    await delay(30);
    assert.strictEqual(h.state.result, 'A\tB\n1\t2');

    // busy 互斥：第二张图不触发第二次推理
    h.ocrDelay = 40;
    const before = h.ocrCount;
    h.send('pick-image', { path: 'c.png', mode: 'text' });
    await delay(5);
    h.send('pick-image', { path: 'd.png', mode: 'text' });
    await delay(5);
    assert.strictEqual(h.ocrCount, before + 1);
    assert.strictEqual(h.state.status, '正在识别…');
    assert.strictEqual(h.state.file, 'c.png');
    await delay(90);
    assert.strictEqual(h.state.busy, false);
    assert.strictEqual(h.state.file, 'c.png');

    // 无文字：中性状态而不是 error
    h.ocrItems = [];
    h.ocrDelay = 2;
    h.send('pick-image', { path: 'empty.png', mode: 'text' });
    await delay(30);
    assert.strictEqual(h.state.error, '');
    assert.strictEqual(h.state.result, '');
    assert.strictEqual(h.state.status, '未识别到文字');
  } finally {
    h.restore();
  }
}

async function scenarioNoInterpreterWithStoredLocal() {
  const h = createHarness({ kv: { 'ocr.engine': 'local' } });
  try {
    h.enter('文字 a.png');
    await delay(40);
    assert.strictEqual(h.state.engine, 'local');
    assert.ok(h.state.error.indexOf('未配置 Node.js / Python 运行环境') >= 0);
    assert.ok(h.state.error.indexOf('设置 → 运行时') >= 0);
    assert.strictEqual(h.chatCalls.length, 0, '显式 local 缺解释器时不得回落到模型');
    assert.strictEqual(h.ocrCount, 0);
  } finally {
    h.restore();
  }
}

async function scenarioPythonOnly() {
  const h = createHarness({ pythonOk: true });
  try {
    h.enter('文字 a.png');
    await delay(50);
    assert.strictEqual(h.state.localRuntime, 'python');
    assert.strictEqual(h.state.engine, 'local');
    assert.strictEqual(h.state.result, 'hi');
    assert.ok(h.runCalls.some((c) => c.runtime === 'python' && c.opts.args));
    assert.ok(!h.runCalls.some((c) => c.runtime === 'node' && c.opts.args));
  } finally {
    h.restore();
  }
}

async function scenarioModelFailureAndAuto() {
  const h = createHarness({ kv: { 'ocr.engine': 'auto' }, chatError: new Error('未配置模型') });
  try {
    h.enter('');
    await delay(40);
    assert.strictEqual(h.state.engineMode, 'auto');
    assert.strictEqual(h.state.engine, 'model');
    h.send('pick-image', { path: 'a.png', mode: 'text' });
    await delay(20);
    assert.ok(h.state.error.indexOf('未配置模型') >= 0);
    assert.ok(h.state.error.indexOf('设置 → 模型') >= 0);
  } finally {
    h.restore();
  }
}

(async () => {
  await scenarioNoRuntime();
  await scenarioLocalAndTableAndBusy();
  await scenarioNoInterpreterWithStoredLocal();
  await scenarioPythonOnly();
  await scenarioModelFailureAndAuto();
  console.log('engine-test: ok');
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
