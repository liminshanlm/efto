'use strict';

const assert = require('assert');
const offline = require('../offline.js');

function jobOf(opts) {
  return JSON.parse(opts.args[0]);
}

// 1) 引擎解析
assert.strictEqual(offline.isEngine('local'), true);
assert.strictEqual(offline.isEngine('model'), true);
assert.strictEqual(offline.isEngine('auto'), true);
assert.strictEqual(offline.isEngine(''), false);
assert.strictEqual(offline.normalizeEngine('bogus'), '');
assert.strictEqual(offline.normalizeEngine('local'), 'local');

assert.deepStrictEqual(offline.resolveEngine('', ''), { mode: 'model', effective: 'model' });
assert.deepStrictEqual(offline.resolveEngine('', 'node'), { mode: 'local', effective: 'local' });
assert.deepStrictEqual(offline.resolveEngine('', 'python'), { mode: 'local', effective: 'local' });
assert.deepStrictEqual(offline.resolveEngine('model', 'node'), { mode: 'model', effective: 'model' });
assert.deepStrictEqual(offline.resolveEngine('auto', 'node'), { mode: 'auto', effective: 'local' });
assert.deepStrictEqual(offline.resolveEngine('auto', ''), { mode: 'auto', effective: 'model' });
// 显式 local 但无解释器：effective 仍是 local，由调用方明确报错，不静默走模型
assert.deepStrictEqual(offline.resolveEngine('local', ''), { mode: 'local', effective: 'local' });

// 2) 脚本拼装
const nodeOpts = offline.buildRunOptions('node', { op: 'warmup' });
assert.strictEqual(typeof nodeOpts.code, 'string');
assert.ok(nodeOpts.code.length > 1000);
assert.ok(nodeOpts.code.indexOf('PP-OCRv6_det_small.onnx') >= 0);
assert.strictEqual(nodeOpts.timeoutMs, 60000);
assert.deepStrictEqual(jobOf(nodeOpts), { op: 'warmup' });

const pyOpts = offline.buildRunOptions('python', { op: 'warmup' });
assert.ok(pyOpts.code.indexOf("sys.path.insert(0, os.path.abspath('vendor'))") >= 0);
assert.strictEqual(pyOpts.timeoutMs, 60000);
assert.throws(() => offline.buildRunOptions('ruby', {}), /不支持的运行时/);

// 3) stdout 解析：容忍前置日志，取最后一行 JSON；支持 \uXXXX 转义的中文
assert.deepStrictEqual(offline.parseStdout('noise\n{"ok":true}\n'), { ok: true });
assert.deepStrictEqual(offline.parseStdout('log\r\n{"ok":true,"text":"\\u4f60\\u597d"}\r\n'), { ok: true, text: '你好' });
assert.strictEqual(offline.parseStdout('not json'), null);

// 4) 结果解释
assert.strictEqual(offline.interpretResult(null, 'node').code, 'RUNTIME_ERROR');
const crash = offline.interpretResult({ ok: true, code: 3, stdout: '', stderr: 'x'.repeat(400) + '尾部错误' }, 'node');
assert.strictEqual(crash.code, 'CRASH');
assert.ok(crash.error.indexOf('退出码 3') >= 0);
assert.ok(crash.error.endsWith('尾部错误'));
assert.ok(crash.error.length < 400, 'stderr 只保留尾部 300 字符');
assert.strictEqual(offline.interpretResult({ ok: true, code: 0, stdout: 'oops', stderr: '' }, 'node').code, 'BAD_OUTPUT');
const scriptErr = offline.interpretResult(
  { ok: true, code: 0, stdout: '{"ok":false,"code":"MODEL_MISSING","error":"离线模型不可用：缺少 a.onnx"}', stderr: '' },
  'node'
);
assert.strictEqual(scriptErr.ok, false);
assert.strictEqual(scriptErr.code, 'MODEL_MISSING');
assert.ok(scriptErr.error.indexOf('a.onnx') >= 0);
assert.deepStrictEqual(
  offline.interpretResult({ ok: true, code: 0, stdout: '{"ok":true,"items":[]}', stderr: '' }, 'node'),
  { ok: true, items: [] }
);

// 5) 拒绝归类
assert.strictEqual(offline.classifyRejection(new Error('脚本执行超时'), 'node').code, 'TIMEOUT');
assert.ok(offline.classifyRejection(new Error('timeout'), 'node').error.indexOf('识别超时') >= 0);
const noRt = offline.classifyRejection(new Error('Python 路径未配置'), 'python');
assert.strictEqual(noRt.code, 'NO_RUNTIME');
assert.ok(noRt.error.indexOf('设置 → 运行时') >= 0);
assert.ok(noRt.error.indexOf('Python') >= 0);
const rtErr = offline.classifyRejection(new Error('x'.repeat(500)), 'node');
assert.strictEqual(rtErr.code, 'RUNTIME_ERROR');
assert.ok(rtErr.error.indexOf('离线引擎执行失败') >= 0);

// 6) createOffline：probe / warmup / recognize / save / 错误不降级
async function run() {
  const calls = [];
  let ocrFail = false;
  const fakeApi = {
    node: {
      run(opts) {
        calls.push({ runtime: 'node', opts });
        if (!opts.args) return Promise.resolve({ ok: true, code: 0, stdout: 'ok', stderr: '' });
        const job = jobOf(opts);
        if (job.op === 'warmup') {
          return new Promise((resolve) => setTimeout(() => resolve({
            ok: true, code: 0, stderr: '',
            stdout: JSON.stringify({ ok: true, runtime: 'node', warmupMs: 15 }) + '\n',
          }), 5));
        }
        if (job.op === 'save') {
          return Promise.resolve({
            ok: true, code: 0, stderr: '',
            stdout: JSON.stringify({ ok: true, path: job.outPath }) + '\n',
          });
        }
        if (ocrFail) {
          return Promise.resolve({
            ok: true, code: 0, stderr: '',
            stdout: JSON.stringify({ ok: false, code: 'MODEL_MISSING', error: '离线模型不可用：缺少 x.onnx' }) + '\n',
          });
        }
        return Promise.resolve({
          ok: true, code: 0, stderr: '',
          stdout: JSON.stringify({
            ok: true, runtime: 'node', warmupMs: 15, elapsedMs: 5,
            items: [{ box: { x: 1, y: 2, w: 3, h: 4 }, text: 'ok', score: 0.9 }],
          }) + '\n',
        });
      },
    },
    python: {
      run() {
        calls.push({ runtime: 'python', opts: {} });
        return Promise.reject(new Error('未配置 Python 解释器'));
      },
    },
  };

  const off = offline.createOffline(fakeApi);
  const probes = await off.probe();
  assert.deepStrictEqual(probes, { node: true, python: false, localRuntime: 'node' });
  const probeCount = calls.length;
  await off.probe();
  assert.strictEqual(calls.length, probeCount, 'probe 结果应缓存');

  const first = await off.recognize('node', { imagePath: 'a.png', mode: 'text' });
  assert.strictEqual(first.items[0].text, 'ok');
  assert.ok(first.coldStartMs > 0, '首次识别应带回冷启动耗时');
  assert.strictEqual(first.warmupMs, 15);
  assert.ok(typeof first.clientMs === 'number');

  const second = await off.recognize('node', { imagePath: 'b.png', mode: 'table' });
  assert.strictEqual(second.coldStartMs, 0, '预热已缓存时不重复记录冷启动');

  const saveCall = calls.filter((c) => c.opts.args && jobOf(c.opts).op === 'save');
  assert.strictEqual(saveCall.length, 0);
  const saved = await off.save('node', 'C:/tmp/a.txt', 'hello');
  assert.strictEqual(saved.path, 'C:/tmp/a.txt');
  const last = calls[calls.length - 1];
  assert.strictEqual(last.opts.timeoutMs, 15000);
  assert.strictEqual(jobOf(last.opts).op, 'save');

  ocrFail = true;
  let err = null;
  try {
    await off.recognize('node', { imagePath: 'c.png', mode: 'text' });
  } catch (e) {
    err = e;
  }
  assert.ok(err && err.code === 'MODEL_MISSING');
  assert.ok(err.message.indexOf('离线模型不可用') >= 0);

  // reset 后重新 probe 且重新预热
  off.reset();
  const countBefore = calls.length;
  await off.probe();
  assert.strictEqual(calls.length, countBefore + 2, 'reset 后 probe 应重新探测');

  // 超时与未配置归类，且不会触发任何模型/重试路径
  const timeoutApi = { node: { run: () => Promise.reject(new Error('执行超时 60000ms')) } };
  const offTimeout = offline.createOffline(timeoutApi);
  let timeoutErr = null;
  try {
    await offTimeout.recognize('node', { imagePath: 'a.png', mode: 'text' });
  } catch (e) {
    timeoutErr = e;
  }
  assert.ok(timeoutErr && timeoutErr.code === 'TIMEOUT');
  assert.ok(timeoutErr.message.indexOf('识别超时') >= 0);

  const noRtApi = { python: { run: () => Promise.reject(new Error('Python 未配置')) } };
  const offNoRt = offline.createOffline(noRtApi);
  let noRtErr = null;
  try {
    await offNoRt.recognize('python', { imagePath: 'a.png', mode: 'text' });
  } catch (e) {
    noRtErr = e;
  }
  assert.ok(noRtErr && noRtErr.code === 'NO_RUNTIME');
  assert.ok(noRtErr.message.indexOf('设置 → 运行时') >= 0);

  console.log('offline-test: ok');
}

run().catch((e) => {
  console.error(e);
  process.exit(1);
});
