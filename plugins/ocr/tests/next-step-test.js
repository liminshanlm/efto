'use strict';

// 「下一步」接线测试（spec 2026-12-27-ocr-translate-handoff）：
// 用假 efto 全局加载 main.js，覆盖真实识别链路后的 offer 行为：
// 非空结果主动点击才提交一次、只提交文本、空结果不提交、重复点击不重复提交、
// 权限拒绝显示原因且不吞错、超过 1 MiB 明确提示且不提交、识别中不提交。

const assert = require('assert');
const path = require('path');

const MAIN = path.resolve(__dirname, '..', 'main.js');

function delay(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function createHarness(opts) {
  opts = opts || {};
  const states = [];
  const logs = [];
  const errors = [];
  const chatCalls = [];
  const offers = [];
  let enterCb = null;
  let mainMsgCb = null;
  let offerError = opts.offerError || null;
  let nextId = 10;

  const api = {
    kv: { get: () => null, set: () => true },
    node: { run: () => Promise.reject(new Error('未配置 node 解释器')) },
    python: { run: () => Promise.reject(new Error('未配置 python 解释器')) },
    ai: {
      models: () => ({ default: 'm1', models: [{ id: 'm1', name: 'test-model' }] }),
      chat: (o) => {
        chatCalls.push(o);
        return Promise.resolve({ content: opts.chatContent === undefined ? ' hello world ' : opts.chatContent });
      },
    },
    output: rows => { assert.ok(rows[0].offerId && rows[0].openNext); return true; },
    pipeline: {
      offer: (o) => {
        if (offerError) throw offerError;
        offers.push(o);
        return { id: nextId++, kind: 'text', bytes: String(o.text || '').length, ttl_secs: 60, receivers: [] };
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
  const origWarn = console.warn;
  const origErr = console.error;
  console.log = (...a) => logs.push(a.join(' '));
  console.warn = (...a) => logs.push(a.join(' '));
  console.error = (...a) => errors.push(a.join(' '));

  global.efto = api;
  delete require.cache[require.resolve(MAIN)];
  require(MAIN);

  return {
    api,
    states,
    logs,
    errors,
    chatCalls,
    offers,
    setOfferError(e) { offerError = e; },
    setChatContent(c) { api.ai.chat = (o) => { chatCalls.push(o); return Promise.resolve({ content: c }); }; },
    get state() { return states[states.length - 1]; },
    enter(payload) { enterCb({ code: 'ocr', payload: payload || '' }); },
    send(name, data) { mainMsgCb({ name, data: data || {} }); },
    restore() { console.log = origLog; console.warn = origWarn; console.error = origErr; },
  };
}

async function scenarioOfferOnceAndTextOnly() {
  const h = createHarness();
  try {
    h.enter('');
    await delay(40);
    // 走真实模型识别路径，结果里带换行与空白，提交应为同样的文本
    h.send('pick-image', { path: 'C:/shots/fixed.png', mode: 'text' });
    await delay(30);
    assert.strictEqual(h.state.result, 'hello world');
    assert.strictEqual(h.offers.length, 0, '识别完成本身不得自动提交');

    // 用户主动点击「下一步」：只提交文本，不带截图路径
    h.send('next-step', { text: h.state.result });
    assert.strictEqual(h.offers.length, 1, '应提交一次');
    assert.deepStrictEqual(h.offers[0], { type: 'text', text: 'hello world', label: 'OCR 结果' });
    assert.ok(!JSON.stringify(h.offers[0]).includes('fixed.png'), '不得附带截图路径');
    assert.ok(h.state.nextInfo.indexOf('已提交') >= 0, JSON.stringify(h.state));
    assert.strictEqual(h.state.result, 'hello world', '提交不得清空 OCR 结果');

    // 重复点击：短时去重，不再次提交
    h.send('next-step', { text: h.state.result });
    h.send('next-step', { text: h.state.result });
    assert.strictEqual(h.offers.length, 1, '重复点击不得重复提交');
    // 「下一步提交」日志只写 id 与字节数，不得包含正文
    assert.ok(h.logs.some((l) => l.indexOf('下一步提交：offer id=') >= 0), JSON.stringify(h.logs));
    assert.ok(
      !h.logs.some((l) => l.includes('hello world')),
      '下一步日志不得写识别正文'
    );
    await delay(140);
  } finally {
    h.restore();
  }
}

async function scenarioEmptyResultDoesNotOffer() {
  const h = createHarness({ chatContent: '   ' });
  try {
    h.enter('');
    await delay(40);
    h.send('pick-image', { path: 'C:/shots/empty.png', mode: 'text' });
    await delay(30);
    assert.strictEqual(h.state.result, '');
    h.send('next-step', { text: '' });
    assert.strictEqual(h.offers.length, 0, '空结果不提交');
    assert.ok(h.state.nextError.indexOf('没有可继续处理') >= 0, JSON.stringify(h.state));
    // 无 data.text 时回退到 state.result（同样为空）
    h.send('next-step', {});
    assert.strictEqual(h.offers.length, 0);
    await delay(140);
  } finally {
    h.restore();
  }
}

async function scenarioOfferErrorShownNotSwallowed() {
  const h = createHarness({
    offerError: new Error('权限 context（接收宿主传入的选中内容 / 默认输出上下文）尚未授权：请在 设置 → 插件 里确认该插件的请求范围'),
  });
  try {
    h.enter('');
    await delay(40);
    h.send('pick-image', { path: 'C:/shots/a.png', mode: 'text' });
    await delay(30);
    h.send('next-step', { text: 'hello world' });
    assert.strictEqual(h.offers.length, 0);
    assert.ok(h.state.nextError.indexOf('尚未授权') >= 0, JSON.stringify(h.state));
    assert.ok(h.state.nextError.indexOf('设置 → 插件') >= 0, JSON.stringify(h.state));
    assert.ok(h.errors.some((l) => l.indexOf('下一步提交失败') >= 0), '错误必须进日志，不得吞掉');
    // 权限拒绝后可修正权限再重试：换掉 offer 实现即可成功
    h.setOfferError(null);
    h.send('next-step', { text: 'hello world' });
    assert.strictEqual(h.offers.length, 1, '权限恢复后应可再次提交');
    await delay(140);
  } finally {
    h.restore();
  }
}

async function scenarioTooLarge() {
  const h = createHarness();
  try {
    h.enter('');
    await delay(40);
    h.send('pick-image', { path: 'C:/shots/big.png', mode: 'text' });
    await delay(30);
    const big = 'x'.repeat(1024 * 1024 + 1);
    h.send('next-step', { text: big });
    assert.strictEqual(h.offers.length, 0, '超过 1 MiB 不得提交');
    assert.ok(h.state.nextError.indexOf('1 MiB') >= 0, JSON.stringify(h.state));
    assert.ok(h.state.nextError.indexOf('过长') >= 0, JSON.stringify(h.state));
    await delay(140);
  } finally {
    h.restore();
  }
}

async function scenarioBusyDoesNotOffer() {
  let resolveChat = null;
  const h = createHarness();
  try {
    h.api.ai.chat = (o) => {
      h.chatCalls.push(o);
      return new Promise((r) => { resolveChat = r; });
    };
    h.enter('');
    await delay(40);
    h.send('pick-image', { path: 'C:/shots/slow.png', mode: 'text' });
    await delay(20);
    assert.strictEqual(h.state.busy, true);
    h.send('next-step', { text: 'previous result' });
    assert.strictEqual(h.offers.length, 0, '识别中不得提交下一步');
    resolveChat({ content: 'done' });
    await delay(20);
    assert.strictEqual(h.state.result, 'done');
    await delay(140);
  } finally {
    h.restore();
  }
}

(async () => {
  await scenarioOfferOnceAndTextOnly();
  await scenarioEmptyResultDoesNotOffer();
  await scenarioOfferErrorShownNotSwallowed();
  await scenarioTooLarge();
  await scenarioBusyDoesNotOffer();
  console.log('next-step-test: ok');
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
