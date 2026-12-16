'use strict';

// 模型校验测试：直接通过 node -e 跑 ocr-node.js 的 SOURCE，传 modelsDir 指到临时目录。
// 校验发生在加载 onnxruntime 之前，所以临时目录放空文件即可快速命中缺失/哈希不符分支。

const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');

const pluginDir = path.resolve(__dirname, '..');
const nodeSource = require(path.join(pluginDir, 'ocr-node.js')).SOURCE;
const pySource = require(path.join(pluginDir, 'ocr-python.js')).SOURCE;

const MODEL_FILES = [
  'PP-OCRv6_det_small.onnx',
  'PP-OCRv6_rec_small.onnx',
  'ppocrv6_dict.txt',
  'ch_ppocr_mobile_v2.0_cls_mobile.onnx',
];

function runNodeJob(modelsDir) {
  const job = { op: 'warmup', modelsDir: modelsDir };
  const r = spawnSync(process.execPath, ['-e', nodeSource, JSON.stringify(job)], {
    cwd: pluginDir,
    encoding: 'utf8',
    maxBuffer: 4 * 1024 * 1024,
  });
  assert.strictEqual(r.status, 0, 'ocr-node 应正常退出: ' + (r.stderr || ''));
  const line = String(r.stdout || '').trim().split('\n').pop();
  return JSON.parse(line);
}

const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'efto-ocr-models-'));
try {
  // 1) 目录为空：缺失第一个模型，点名文件
  const emptyDir = path.join(tmpRoot, 'empty');
  fs.mkdirSync(emptyDir);
  const r1 = runNodeJob(emptyDir);
  assert.strictEqual(r1.ok, false);
  assert.strictEqual(r1.code, 'MODEL_MISSING');
  assert.ok(r1.error.indexOf('离线模型不可用') >= 0);
  assert.ok(r1.error.indexOf('PP-OCRv6_det_small.onnx') >= 0);

  // 2) 只缺 cls 模型：点名 cls 文件
  const missingCls = path.join(tmpRoot, 'missing-cls');
  fs.mkdirSync(missingCls);
  for (const name of MODEL_FILES) {
    if (name === 'ch_ppocr_mobile_v2.0_cls_mobile.onnx') continue;
    fs.writeFileSync(path.join(missingCls, name), 'x');
  }
  const r2 = runNodeJob(missingCls);
  assert.strictEqual(r2.ok, false);
  assert.strictEqual(r2.code, 'MODEL_MISSING');
  assert.ok(r2.error.indexOf('ch_ppocr_mobile_v2.0_cls_mobile.onnx') >= 0);

  // 3) 四个文件都在但内容不对：哈希不符并点名文件
  const badHash = path.join(tmpRoot, 'bad-hash');
  fs.mkdirSync(badHash);
  for (const name of MODEL_FILES) fs.writeFileSync(path.join(badHash, name), 'not-a-real-model');
  const r3 = runNodeJob(badHash);
  assert.strictEqual(r3.ok, false);
  assert.strictEqual(r3.code, 'MODEL_HASH_MISMATCH');
  assert.ok(r3.error.indexOf('哈希不符') >= 0);
  assert.ok(r3.error.indexOf('PP-OCRv6_det_small.onnx') >= 0);
} finally {
  fs.rmSync(tmpRoot, { recursive: true, force: true });
}

// 4) Python 源码必须显式把 vendor 插到 sys.path 最前，并包含四个模型与哈希
assert.ok(pySource.indexOf("sys.path.insert(0, os.path.abspath('vendor'))") >= 0);
for (const name of MODEL_FILES) {
  assert.ok(pySource.indexOf(name) >= 0, 'Python 源码缺少模型名 ' + name);
}
assert.ok(pySource.indexOf('MODEL_HASH_MISMATCH') >= 0);

console.log('models-test: ok');
