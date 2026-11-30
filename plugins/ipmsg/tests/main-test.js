'use strict';

// ipmsg/tests/main-test.js —— 用桩宿主加载 main.js，验证两条只有 V8 侧能做的事：
// clip-image（剪贴板位图 → 独立命名的 PNG）与 thumb（本地图片 → data URL 缓存）。
//
// 桩只实现 main.js 真正调用到的 efto 成员。注意：沙箱环境禁止 Node 起子进程
// （spawn EPERM），所以 efto.node.run 用 vm 在隔离上下文里执行 main.js 生成的代码文本，
// argv / stdout 按宿主 `node -e <code> <args...>` 的语义构造。被测代码与参数传递不变。

const fs = require('fs');
const os = require('os');
const path = require('path');
const vm = require('vm');

const pluginDir = path.resolve(__dirname, '..');
const sent = [];
const hooks = {};
const fixedClip = path.join(os.tmpdir(), 'efto', 'clipboard.png');

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}

function waitFor(predicate, ms) {
  return new Promise((resolve) => {
    const t0 = Date.now();
    const timer = setInterval(() => {
      if (predicate()) { clearInterval(timer); resolve(true); }
      else if (Date.now() - t0 > ms) { clearInterval(timer); resolve(false); }
    }, 30);
  });
}

function stubClipboardPng() {
  fs.mkdirSync(path.dirname(fixedClip), { recursive: true });
  // 1x1 PNG
  const png = Buffer.from(
    '89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489' +
    '0000000d49444154789c6360000002000100ffff03000006000557bfabd40000000049454e44ae426082',
    'hex'
  );
  fs.writeFileSync(fixedClip, png);
  return fixedClip;
}

global.efto = {
  platform: 'win32',
  version: '0.1.0',
  locale: 'zh-CN',
  kv: { get: () => 'test-token-0123456789', set: () => true },
  node: {
    run(opts) {
      return new Promise((resolve) => {
        let stdout = '';
        let stderr = '';
        const sandbox = {
          require,
          process: {
            argv: ['node', ...(opts.args || [])],
            stdout: { write: (c) => { stdout += String(c); return true; } },
            stderr: { write: (c) => { stderr += String(c); } },
            exit(code) { throw new Error('exit ' + code); },
          },
          console: {
            log: (m) => { stdout += String(m) + '\n'; },
            error: (m) => { stderr += String(m) + '\n'; },
          },
          Buffer,
          setTimeout,
        };
        try {
          vm.runInNewContext(opts.code, sandbox, { filename: 'clip-copy.js', timeout: 10000 });
          resolve({ runtime: 'node', ok: true, code: 0, stdout, stderr });
        } catch (e) {
          resolve({ runtime: 'node', ok: true, code: 1, stdout, stderr: stderr + String(e && e.message) });
        }
      });
    },
  },
  ipcMessage(name, data) {
    sent.push({ name, data });
    return Promise.resolve({ ok: true });
  },
  onPluginEnter(fn) { hooks.enter = fn; },
  onPluginOut() {},
  onMainMessage(fn) { hooks.main = fn; },
  onMessage() {},
  onUiClosed() {},
  showUI() { return Promise.resolve({ ok: true }); },
  pasteImage() { return stubClipboardPng(); },
  imagePreview(p) {
    try {
      const st = fs.statSync(p);
      if (!st.isFile()) return '';
      return 'data:image/png;base64,AAAA';
    } catch (e) {
      return '';
    }
  },
};

require(path.join(pluginDir, 'main.js'));

const clipResults = () => sent.filter((x) => x.name === 'clip-image');
const thumbResults = () => sent.filter((x) => x.name === 'thumb');

(async function () {
  // 1) 连续两次粘贴位图：每次落成独立文件，第二次不能覆盖第一次
  hooks.main({ name: 'clip-image', data: { requestId: 'r1' } });
  await waitFor(() => clipResults().length === 1, 15000);
  const first = clipResults()[0];
  ok('clip-image 有结果', !!first, JSON.stringify(first));
  ok('clip-image 无错误', first && !first.data.error, first && first.data.error);
  const p1 = first && first.data.path;
  ok('落盘在 %TEMP%\\efto-ipmsg', !!p1 && p1.indexOf(path.join(os.tmpdir(), 'efto-ipmsg')) === 0, String(p1));
  ok('文件名带 pasted-image-', !!p1 && /pasted-image-/.test(path.basename(p1)), String(p1));
  ok('落盘文件存在且非空', !!p1 && fs.existsSync(p1) && fs.statSync(p1).size > 0,
    p1 && fs.existsSync(p1) ? String(fs.statSync(p1).size) : 'missing');
  ok('requestId 原样回传', first && first.data.requestId === 'r1', JSON.stringify(first && first.data));

  hooks.main({ name: 'clip-image', data: { requestId: 'r2' } });
  await waitFor(() => clipResults().length === 2, 15000);
  const p2 = clipResults()[1] && clipResults()[1].data.path;
  ok('第二次粘贴得到不同文件', !!p1 && !!p2 && p1 !== p2, p1 + ' | ' + p2);
  ok('第一次的文件未被覆盖', !!p1 && fs.existsSync(p1) && fs.statSync(p1).size > 0, String(p1));

  // 2) 缩略图：存在 → data URL；缺失 → 空串不抛错；第二次走缓存
  hooks.main({ name: 'thumb', data: { requestId: 't1', path: p1 } });
  await waitFor(() => thumbResults().length === 1, 5000);
  const t1 = thumbResults()[0];
  ok('thumb 返回 data URL', !!t1 && t1.data.preview.indexOf('data:image/') === 0,
    JSON.stringify(t1 && { p: t1.data.path, len: t1.data.preview.length }));

  hooks.main({ name: 'thumb', data: { requestId: 't2', path: path.join(os.tmpdir(), 'ipmsg-no-such.png') } });
  await waitFor(() => thumbResults().length === 2, 5000);
  const t2 = thumbResults()[1];
  ok('缺文件时缩略图为空且无异常', !!t2 && t2.data.preview === '' && !t2.data.error,
    JSON.stringify(t2 && t2.data));

  hooks.main({ name: 'thumb', data: { requestId: 't3', path: p1 } });
  await waitFor(() => thumbResults().length === 3, 5000);
  const t3 = thumbResults()[2];
  ok('同一路径命中缓存', !!t3 && t3.data.preview === (t1 && t1.data.preview),
    JSON.stringify(t3 && { len: t3.data.preview.length }));

  // 3) 剪贴板里没有图片时不能当成功
  global.efto.pasteImage = () => '';
  hooks.main({ name: 'clip-image', data: { requestId: 'r3' } });
  await waitFor(() => clipResults().length === 3, 5000);
  const empty = clipResults()[2];
  ok('剪贴板无图片时回空路径', !!empty && empty.data.path === '' && !empty.data.error,
    JSON.stringify(empty && empty.data));

  // 4) pasteImage 抛错时把原文透出
  global.efto.pasteImage = () => { throw new Error('cli 模式不提供 pasteImage'); };
  hooks.main({ name: 'clip-image', data: { requestId: 'r4' } });
  await waitFor(() => clipResults().length === 4, 5000);
  const failed = clipResults()[3];
  ok('pasteImage 抛错时透出原文', !!failed && /pasteImage/.test(failed.data.error),
    JSON.stringify(failed && failed.data));

  for (const r of results) {
    console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
  }
  const bad = results.filter((r) => !r.pass).length;
  console.log(`\n${results.length - bad}/${results.length} passed`);
  process.exit(bad ? 1 : 0);
})();