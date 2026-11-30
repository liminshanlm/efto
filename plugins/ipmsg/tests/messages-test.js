'use strict';

// ipmsg/tests/messages-test.js —— 消息区渲染的回归测试。
//
// 背景：renderChat 每 800ms 被轮询调用一次。整段重建消息列表会把用户正在读的滚动位置
// 拽回底部、并清掉正在选中的文字；缩略图异步返回时重绘整表也有同样问题。
// 所以消息区按签名短路，缩略图回来只补对应那张图。这里守住四件事：
//   1) 内容没变时，消息节点引用不变（滚动位置与选区不被清掉）；
//   2) 会话切换一定会重绘，并滚到最新；
//   3) 停在底部时新消息会跟随，往上翻着看时不被拽回去；
//   4) 缩略图回来只改对应 <img>，不重绘整表。

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const pluginDir = path.resolve(__dirname, '..');
const src = fs.readFileSync(path.join(pluginDir, 'ui.js'), 'utf8');

// ---------------- 最小 DOM 桩 ----------------

function makeElement(tag) {
  const el = {
    tagName: String(tag).toUpperCase(),
    className: '',
    textContent: '',
    title: '',
    alt: '',
    src: '',
    hidden: false,
    dataset: {},
    childNodes: [],
    parentNode: null,
    scrollTop: 0,
    scrollHeight: 1000,
    clientHeight: 400,
    get children() { return this.childNodes.slice(); },
    appendChild(child) {
      if (child.parentNode) child.parentNode.removeChild(child);
      child.parentNode = this;
      this.childNodes.push(child);
      return child;
    },
    removeChild(child) {
      const at = this.childNodes.indexOf(child);
      if (at >= 0) this.childNodes.splice(at, 1);
      child.parentNode = null;
      return child;
    },
    addEventListener() {},
    querySelectorAll(sel) {
      // 只支持 .file-thumb 这一种选择器——测试里也只用到它
      const want = sel.replace(/^\./, '');
      const out = [];
      (function walk(n) {
        for (const c of n.childNodes) {
          if (c.className === want) out.push(c);
          walk(c);
        }
      })(el);
      return out;
    },
    set innerHTML(v) {
      if (v === '') {
        for (const c of this.childNodes) c.parentNode = null;
        this.childNodes = [];
      }
    },
    get innerHTML() { return ''; },
  };
  return el;
}

// ---------------- 切出被测源码 ----------------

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

const messagesEl = makeElement('div');

// renderMessages 依赖的一组外部符号，全部在这里给最小实现。
const prelude = [
  'var messagesEl = __messagesEl;',
  'var messagesSig = "";',
  'var messagesPeer = "";',
  'var thumbs = {};',
  'var selected = "";',
  'var threads = {};',
  'var IMAGE_EXT = /\\.(png|jpe?g|webp|gif|bmp)$/i;',
  'var ensureThumb = function () {};',
  'var revealFile = function () {};',
  'var copyPath = function () {};',
  'var isImagePath = function (p) { return IMAGE_EXT.test(String(p || "")); };',
  'var fmtSize = function (n) { return Number(n) + " B"; };',
  'var baseName = function (p) {',
  '  var s = String(p || "");',
  '  var i = Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\\\"));',
  '  return i >= 0 ? s.slice(i + 1) : s;',
  '};',
  'var fmtTime = function () { return "12:00"; };',
  'var emptyLine = function (text) {',
  '  var p = document.createElement("p");',
  '  p.className = "msg-empty";',
  '  p.textContent = text;',
  '  return p;',
  '};',
].join('\n');

const parts = ['currentMessagesSig', 'fileBlock', 'renderMessages', 'applyThumb'].map(extractFn);

const sandbox = { __messagesEl: messagesEl, document: { createElement: makeElement } };
vm.createContext(sandbox);
vm.runInContext(prelude + '\n' + parts.join('\n'), sandbox, { filename: 'messages.js' });

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}

const conv = (id, online) => ({ id: id, name: id, online: online !== false, peer: null });

// ---------------- 用例 ----------------

// 1) 首轮渲染：三条消息都在
sandbox.threads = {
  P: {
    name: 'P', ip: '10.0.0.1', messages: [
      { dir: 'in', text: 'a', ts: 1 },
      { dir: 'out', text: 'b', ts: 2 },
      { dir: 'in', text: '文件：x.png', file: { path: 'C:\\d\\x.png', name: 'x.png', size: 10 }, ts: 3 }
    ]
  }
};
sandbox.renderMessages(conv('P'));
ok('首轮渲染出三条消息', messagesEl.children.length === 3, String(messagesEl.children.length));
const firstRow = messagesEl.children[0];
ok('文件消息渲染成 has-file 气泡',
  messagesEl.children[2].childNodes[0].className.indexOf('has-file') >= 0);

// 2) 内容没变时反复渲染：节点引用不变（滚动位置与选区不被清掉）
for (let i = 0; i < 5; i++) sandbox.renderMessages(conv('P'));
ok('内容没变时不重建消息节点', messagesEl.children[0] === firstRow);

// 3) 新增一条消息（停在底部）：会重绘并滚到最新
messagesEl.scrollTop = 600; // 1000 - 600 - 400 = 0 < 24，视为贴在底部
sandbox.threads.P.messages.push({ dir: 'in', text: 'c', ts: 9 });
sandbox.renderMessages(conv('P'));
ok('新消息触发重绘', messagesEl.children.length === 4, String(messagesEl.children.length));
ok('贴在底部时跟随到最新', messagesEl.scrollTop === messagesEl.scrollHeight,
  messagesEl.scrollTop + '/' + messagesEl.scrollHeight);

// 4) 往上翻着看时来新消息：保持原位置，不被拽回底部
messagesEl.scrollTop = 100; // 1000 - 100 - 400 = 500 >= 24，视为不在底部
sandbox.threads.P.messages.push({ dir: 'in', text: 'd', ts: 10 });
sandbox.renderMessages(conv('P'));
ok('不在底部时保持阅读位置', messagesEl.scrollTop === 100, String(messagesEl.scrollTop));

// 5) 切到另一个会话：一定重绘，并滚到最新
sandbox.threads.Q = {
  name: 'Q', messages: [{ dir: 'in', text: 'q1', ts: 20 }, { dir: 'in', text: 'q2', ts: 21 }]
};
sandbox.renderMessages(conv('Q'));
ok('切换会话一定会重绘', messagesEl.children.length === 2, String(messagesEl.children.length));
ok('切换会话后滚到最新', messagesEl.scrollTop === messagesEl.scrollHeight,
  messagesEl.scrollTop + '/' + messagesEl.scrollHeight);
const qFirst = messagesEl.children[0];
sandbox.renderMessages(conv('Q'));
ok('同会话重复渲染不重建', messagesEl.children[0] === qFirst);

// 6) 在线状态变化要重绘（离线提示文案会变）
sandbox.threads.R = { name: 'R', messages: [] };
sandbox.renderMessages(conv('R', true));
const emptyOnline = messagesEl.children[0].textContent;
sandbox.renderMessages(conv('R', false));
const emptyOffline = messagesEl.children[0].textContent;
ok('在线/离线的空会话提示不同', emptyOnline !== emptyOffline,
  JSON.stringify([emptyOnline, emptyOffline]));

// 7) 缩略图回来只补对应那张图，不重绘整表
sandbox.threads.S = {
  name: 'S', messages: [
    { dir: 'in', text: '文件：a.png', file: { path: 'C:\\d\\a.png', name: 'a.png', size: 1 }, ts: 30 },
    { dir: 'in', text: '文件：b.png', file: { path: 'C:\\d\\b.png', name: 'b.png', size: 1 }, ts: 31 },
    { dir: 'out', text: '文字', ts: 32 }
  ]
};
sandbox.renderMessages(conv('S'));
const rowA = messagesEl.children[0];
const rowB = messagesEl.children[1];
const imgs = messagesEl.querySelectorAll('.file-thumb');
ok('两个图片消息各有一个缩略图占位', imgs.length === 2, String(imgs.length));
ok('缩略图带 data-file-path', imgs[0].dataset.filePath === 'C:\\d\\a.png',
  String(imgs[0].dataset.filePath));
ok('缩略图初始隐藏', imgs[0].hidden === true);

sandbox.applyThumb('C:\\d\\a.png', 'data:image/png;base64,AAA');
ok('补图后对应缩略图可见', imgs[0].hidden === false && imgs[0].src.indexOf('data:image') === 0,
  imgs[0].src);
ok('另一张图不受影响', imgs[1].hidden === true && imgs[1].src === '');
ok('补图不重绘整表', messagesEl.children[0] === rowA && messagesEl.children[1] === rowB);

sandbox.applyThumb('C:\\d\\b.png', '');
ok('空预览不会把图设成空 src', imgs[1].hidden === true && imgs[1].src === '');

for (const r of results) {
  console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
}
const bad = results.filter((r) => !r.pass).length;
console.log(`\n${results.length - bad}/${results.length} passed`);
process.exit(bad ? 1 : 0);