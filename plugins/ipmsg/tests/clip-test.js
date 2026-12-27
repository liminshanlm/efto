'use strict';

// ipmsg/tests/clip-test.js —— 单测 service.js 里 readClipboardFiles 的过滤逻辑。
//
// 不真起 PowerShell：把 service.js 里那个函数的源码切出来，在隔离上下文里跑，
// 只替换 execFile 与 fileMeta。覆盖"不许静默成功"的几条边界。

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const pluginDir = path.resolve(__dirname, '..');
// Git for Windows 检出 CRLF；抽取函数前统一换行，测试不依赖工作树换行风格。
const src = fs.readFileSync(path.join(pluginDir, 'service.js'), 'utf8').replace(/\r\n/g, '\n');

const start = src.indexOf('function readClipboardFiles()');
if (start < 0) {
  console.error('service.js 里找不到 readClipboardFiles');
  process.exit(1);
}
const end = src.indexOf('\n}\n', start) + 3;
const body = src.slice(start, end);

const sandbox = {
  path,
  fs,
  __dirname: pluginDir,
  process: { platform: 'win32' },
  __stdout: '',
  __stderr: '',
  __error: null,
  __cmd: '',
  __args: [],
  execFile(cmd, args, opts, cb) {
    sandbox.__cmd = cmd;
    sandbox.__args = args;
    cb(sandbox.__error, sandbox.__stdout, sandbox.__stderr);
  },
  // 与 service.js 里的 fileMeta 同样的语义：只接受存在且是文件的路径
  fileMeta(p) {
    try {
      const st = fs.statSync(p);
      return st.isFile() ? { ok: true, file: { path: p } } : { ok: false, error: '只能发送文件' };
    } catch (e) {
      return { ok: false, error: '文件不存在或无法读取' };
    }
  },
};
vm.createContext(sandbox);
vm.runInContext(body, sandbox, { filename: 'readClipboardFiles.js' });

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}

(async function () {
  const tmp = path.join(require('os').tmpdir(), 'ipmsg-clip-test');
  fs.mkdirSync(tmp, { recursive: true });
  const real = path.join(tmp, 'real.txt');
  fs.writeFileSync(real, 'x');
  const gone = path.join(tmp, 'gone.txt');
  try { fs.unlinkSync(gone); } catch (e) { /* 本来就不存在 */ }

  sandbox.__stdout = JSON.stringify({ files: [real, gone], error: '' });
  const r1 = await sandbox.readClipboardFiles();
  ok('有效文件保留', r1.ok && r1.files.length === 1 && r1.files[0] === real, JSON.stringify(r1));
  ok('失效文件进 missing', r1.missing.length === 1 && /gone\.txt$/.test(r1.missing[0]),
    JSON.stringify(r1.missing));

  sandbox.__stdout = JSON.stringify({ files: [], error: '' });
  const r2 = await sandbox.readClipboardFiles();
  ok('空剪贴板 ok:true 且数组为空', r2.ok === true && r2.files.length === 0 && r2.missing.length === 0,
    JSON.stringify(r2));

  sandbox.__stdout = JSON.stringify({ files: [], error: 'Clipboard unavailable' });
  const r3 = await sandbox.readClipboardFiles();
  ok('脚本报错透出原文', r3.ok === false && /Clipboard unavailable/.test(r3.error), JSON.stringify(r3));

  sandbox.__stdout = 'not json';
  const r4 = await sandbox.readClipboardFiles();
  ok('输出非 JSON 判失败', r4.ok === false && /读取剪贴板失败/.test(r4.error), JSON.stringify(r4));

  sandbox.__stdout = '';
  sandbox.__error = new Error('spawn EPERM');
  sandbox.__stderr = 'spawn EPERM';
  const r5 = await sandbox.readClipboardFiles();
  ok('起不来子进程时透出 stderr', r5.ok === false && /EPERM/.test(r5.error), JSON.stringify(r5));
  sandbox.__error = null;
  sandbox.__stderr = '';

  sandbox.__stdout = JSON.stringify({ files: [1, '', null, real], error: '' });
  const r6 = await sandbox.readClipboardFiles();
  ok('非字符串路径被丢弃', r6.ok && r6.files.length === 1 && r6.missing.length === 0, JSON.stringify(r6));

  // macOS 分支：读 NSPasteboard 的 file-url，同样做字符串过滤与存在性检查
  sandbox.process.platform = 'darwin';
  sandbox.__stdout = JSON.stringify({ files: [real, gone], error: '' });
  const r7 = await sandbox.readClipboardFiles();
  ok('macOS 走 osascript', sandbox.__cmd === 'osascript', sandbox.__cmd);
  ok('macOS 用 JXA 读 NSPasteboard',
    sandbox.__args.indexOf('-l') >= 0 && sandbox.__args.indexOf('JavaScript') >= 0 &&
    /NSPasteboard/.test(sandbox.__args.join('\n')), sandbox.__args.join(' '));
  ok('macOS 有效文件保留、失效文件进 missing',
    r7.ok && r7.files.length === 1 && r7.files[0] === real &&
    r7.missing.length === 1 && /gone\.txt$/.test(r7.missing[0]), JSON.stringify(r7));

  sandbox.__stdout = JSON.stringify({ files: [], error: 'not authorized' });
  const r8 = await sandbox.readClipboardFiles();
  ok('macOS 脚本报错透出原文', r8.ok === false && /not authorized/.test(r8.error), JSON.stringify(r8));

  sandbox.__stdout = '';
  sandbox.__error = new Error('spawn EACCES');
  sandbox.__stderr = 'spawn EACCES';
  const r9 = await sandbox.readClipboardFiles();
  ok('macOS 起不来 osascript 时透出 stderr', r9.ok === false && /EACCES/.test(r9.error), JSON.stringify(r9));
  sandbox.__error = null;
  sandbox.__stderr = '';
  sandbox.process.platform = 'win32';

  try { fs.unlinkSync(real); } catch (e) { /* 已删 */ }

  for (const r of results) {
    console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
  }
  const bad = results.filter((r) => !r.pass).length;
  console.log(`\n${results.length - bad}/${results.length} passed`);
  process.exit(bad ? 1 : 0);
})();
