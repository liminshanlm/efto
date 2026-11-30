'use strict';

// ipmsg/tests/ui-test.js —— 验证 ui.js 里决定行为的纯逻辑：粘贴判定、离线会话 IP 取用、
// 文件气泡依赖的路径/大小格式化、以及持久化反序列化。
//
// ui.js 是 IIFE，且依赖 DOM。这里按函数名把纯函数源码切出来放到隔离上下文里跑，
// 不引入 jsdom，也不改动 ui.js 的写法。切片失败的函数名会直接报错（避免测试静默失效）。

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const pluginDir = path.resolve(__dirname, '..');
const src = fs.readFileSync(path.join(pluginDir, 'ui.js'), 'utf8');

// 从 `function name(` 起按大括号配对切出完整函数体
function extractFn(name) {
  const start = src.indexOf('function ' + name + '(');
  if (start < 0) throw new Error('ui.js 里找不到 function ' + name);
  let depth = 0;
  let seen = false;
  for (let i = start; i < src.length; i++) {
    const ch = src[i];
    if (ch === '{') { depth++; seen = true; }
    else if (ch === '}') {
      depth--;
      if (seen && depth === 0) return src.slice(start, i + 1);
    }
  }
  throw new Error('function ' + name + ' 的大括号没有闭合');
}

const names = [
  'clipboardHasFiles',
  'clipboardHasImage',
  'isImagePath',
  'fmtSize',
  'baseName',
  'trimThread',
  'ensureThread',
  'parseThreads',
  'conversations',
  'conversationOf',
];

const parts = names.map(extractFn);
const imageExtLine = src.match(/var IMAGE_EXT = .*;/);
if (!imageExtLine) throw new Error('ui.js 里找不到 IMAGE_EXT');

const prelude = [
  'var threads = {};',
  'var live = {};',
  'var state = { peers: [] };',
  imageExtLine[0],
  'var saveThreads = function () {};',
].join('\n');

const sandbox = {};
vm.createContext(sandbox);
vm.runInContext(prelude + '\n' + parts.join('\n'), sandbox, { filename: 'ui-pure.js' });

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}

// ---------------- 粘贴判定 ----------------

ok('资源管理器复制文件 → 识别为文件',
  sandbox.clipboardHasFiles({ types: ['Files'] }) === true);
ok('多类型里含 Files → 仍识别为文件',
  sandbox.clipboardHasFiles({ types: ['text/plain', 'Files'] }) === true);
ok('纯文本 → 不算文件',
  sandbox.clipboardHasFiles({ types: ['text/plain'] }) === false);
ok('空剪贴板 → 不算文件', sandbox.clipboardHasFiles({}) === false);
ok('null 剪贴板不抛错', sandbox.clipboardHasFiles(null) === false);

ok('位图 item → 识别为图片',
  sandbox.clipboardHasImage({ items: [{ kind: 'file', type: 'image/png' }] }) === true);
ok('文本 item → 不算图片',
  sandbox.clipboardHasImage({ items: [{ kind: 'string', type: 'text/plain' }] }) === false);
ok('非 file 的 image kind → 不算图片',
  sandbox.clipboardHasImage({ items: [{ kind: 'other', type: 'image/png' }] }) === false);
ok('空 items 不抛错', sandbox.clipboardHasImage({}) === false);

// ---------------- 图片识别与格式化 ----------------

ok('png 判为图片', sandbox.isImagePath('C:\\a\\b.PNG') === true);
ok('jpeg 判为图片', sandbox.isImagePath('/tmp/x.jpeg') === true);
ok('txt 不判为图片', sandbox.isImagePath('C:\\a\\b.txt') === false);
ok('空路径不判为图片', sandbox.isImagePath('') === false);

ok('fmtSize 字节', sandbox.fmtSize(512) === '512 B', sandbox.fmtSize(512));
ok('fmtSize KB', sandbox.fmtSize(2048) === '2.0 KB', sandbox.fmtSize(2048));
ok('fmtSize MB', sandbox.fmtSize(3 * 1024 * 1024) === '3.0 MB', sandbox.fmtSize(3 * 1024 * 1024));
ok('fmtSize 非法值当 0', sandbox.fmtSize('abc') === '0 B', sandbox.fmtSize('abc'));

ok('baseName 取反斜杠后的名字', sandbox.baseName('C:\\x\\y\\a.png') === 'a.png',
  sandbox.baseName('C:\\x\\y\\a.png'));
ok('baseName 取斜杠后的名字', sandbox.baseName('a/b/c.txt') === 'c.txt', sandbox.baseName('a/b/c.txt'));
ok('baseName 无分隔符时原样', sandbox.baseName('only.txt') === 'only.txt');

// ---------------- 会话反序列化 ----------------

const parsed = sandbox.parseThreads({
  peer1: {
    name: 'host-a',
    ip: '192.168.1.20',
    messages: [
      { dir: 'in', text: 'hi', ts: 1 },
      { dir: 'out', text: '文件：a.png', ts: 2, file: { path: 'C:\\d\\a.png', name: 'a.png', size: 12 } },
      { dir: 'out', text: 'no file', ts: 3 },
      { dir: 'bad', text: 'x', ts: 4 },
      { dir: 'in', text: 5, ts: 6 },
    ],
  },
  peer2: { name: 'host-b', messages: [] },
  broken: { messages: 'not-array' },
});
ok('会话保留 ip', parsed.peer1 && parsed.peer1.ip === '192.168.1.20', JSON.stringify(parsed.peer1 && parsed.peer1.ip));
ok('非法消息被丢弃', parsed.peer1.messages.length === 3, String(parsed.peer1.messages.length));
ok('文件消息保留 file', !!parsed.peer1.messages[1].file &&
  parsed.peer1.messages[1].file.path === 'C:\\d\\a.png', JSON.stringify(parsed.peer1.messages[1]));
ok('普通消息不带 file', parsed.peer1.messages[2].file === undefined);
ok('缺 ip 的会话 ip 为空串', parsed.peer2.ip === '', JSON.stringify(parsed.peer2.ip));
ok('结构损坏的会话被跳过', parsed.broken === undefined);

// ---------------- 离线会话的 IP 取用 ----------------

sandbox.threads = {
  online1: { name: 'live-one', ip: '10.0.0.1', messages: [] },
  offline1: { name: 'gone', ip: '192.168.1.30', messages: [{ dir: 'in', text: 'x', ts: 10 }] },
  offlineNoIp: { name: 'legacy', messages: [{ dir: 'in', text: 'y', ts: 5 }] },
};
sandbox.live = { online1: { id: 'online1', name: 'live-one', ip: '10.0.0.1' } };
sandbox.state = { peers: [{ id: 'online1', name: 'live-one', ip: '10.0.0.1' }] };

const convs = sandbox.conversations();
const byId = (id) => convs.find((c) => c.id === id);
ok('在线会话排在离线前', convs[0].id === 'online1', convs.map((c) => c.id).join(','));
ok('离线会话带最后一次 IP', !!byId('offline1') && byId('offline1').ip === '192.168.1.30',
  byId('offline1') && byId('offline1').ip);
ok('离线无 IP 的历史会话 ip 为空', !!byId('offlineNoIp') && byId('offlineNoIp').ip === '',
  byId('offlineNoIp') && JSON.stringify(byId('offlineNoIp').ip));
ok('离线会话 online=false', !!byId('offline1') && byId('offline1').online === false);

const cOff = sandbox.conversationOf('offline1');
ok('conversationOf 给离线会话保留 IP', !!cOff && cOff.ip === '192.168.1.30' && cOff.online === false,
  cOff && JSON.stringify(cOff.ip));
const cLegacy = sandbox.conversationOf('offlineNoIp');
ok('conversationOf 对无 IP 会话不回退猜测', !!cLegacy && cLegacy.ip === '', cLegacy && JSON.stringify(cLegacy.ip));
const cLive = sandbox.conversationOf('online1');
ok('conversationOf 在线会话标 online', !!cLive && cLive.online === true);

for (const r of results) {
  console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
}
const bad = results.filter((r) => !r.pass).length;
console.log(`\n${results.length - bad}/${results.length} passed`);
process.exit(bad ? 1 : 0);