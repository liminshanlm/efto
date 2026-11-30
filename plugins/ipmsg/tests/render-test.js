'use strict';

// ipmsg/tests/render-test.js —— 侧栏列表的 DOM 复用回归测试。
//
// 背景：renderPeers() 每 800ms 被轮询调用一次。最初实现是 `innerHTML = ''` 整表重建，
// 而离线行的「检测」按钮靠 CSS :hover 显形——整表重建会清掉 hover，按钮闪烁且点不中。
// 改成按行签名复用节点后，必须守住三件事：
//   1) 内容没变时，节点引用不变（hover 不丢）；
//   2) 内容变了要换节点，且旧节点不能留在列表里（否则出现重复行）；
//   3) 行消失时节点要摘掉。
//
// 没有 jsdom 依赖，这里用一个够用的最小 DOM 桩：createElement / appendChild /
// insertBefore / removeChild / children / parentNode / innerHTML / className / dataset。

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
    hidden: false,
    dataset: {},
    childNodes: [],
    parentNode: null,
    get children() { return this.childNodes.slice(); },
    appendChild(child) {
      if (child.parentNode) child.parentNode.removeChild(child);
      child.parentNode = this;
      this.childNodes.push(child);
      return child;
    },
    insertBefore(child, ref) {
      if (child.parentNode) child.parentNode.removeChild(child);
      const at = ref ? this.childNodes.indexOf(ref) : -1;
      child.parentNode = this;
      if (at < 0) this.childNodes.push(child);
      else this.childNodes.splice(at, 0, child);
      return child;
    },
    removeChild(child) {
      const at = this.childNodes.indexOf(child);
      if (at >= 0) this.childNodes.splice(at, 1);
      child.parentNode = null;
      return child;
    },
    addEventListener() {},
    set innerHTML(v) {
      // ui.js 只在清空时用 innerHTML，这里如实实现"清空即摘掉所有子节点"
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

const peersEl = makeElement('ul');
const peerCountEl = makeElement('span');
const emptyPeersEl = makeElement('p');

const prelude = [
  'var peersEl = __peersEl;',
  'var peerCountEl = __countEl;',
  'var emptyPeersEl = __emptyEl;',
  'var peerRows = {};',
  'var live = {};',
  'var state = { peers: [], requests: [], unread: {}, running: true };',
  'var threads = {};',
  'var svc = { state: "ready" };',
  'var selected = "";',
  'var requestFor = function (id) { return null; };',
  'var refreshLive = function () {',
  '  live = {};',
  '  for (var i = 0; i < state.peers.length; i++) {',
  '    if (state.peers[i] && state.peers[i].id) live[state.peers[i].id] = state.peers[i];',
  '  }',
  '};',
].join('\n');

const parts = ['conversations', 'peerSig', 'peerRow', 'renderPeers'].map(extractFn);

const sandbox = {
  __peersEl: peersEl,
  __countEl: peerCountEl,
  __emptyEl: emptyPeersEl,
  document: { createElement: makeElement },
};
vm.createContext(sandbox);
vm.runInContext(prelude + '\n' + parts.join('\n'), sandbox, { filename: 'render.js' });

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}

const setPeers = (peers) => { sandbox.state.peers = peers; };

// ---------------- 用例 ----------------

// 1) 一轮渲染：两行都在
setPeers([
  { id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true },
  { id: 'B', name: 'pc-b', ip: '10.0.0.2', online: false },
]);
sandbox.renderPeers();
ok('首轮渲染出两行', peersEl.children.length === 2, String(peersEl.children.length));
const rowA1 = peersEl.children[0];
const rowB1 = peersEl.children[1];
ok('行上带 data-peer-id', rowA1.dataset.peerId === 'A' && rowB1.dataset.peerId === 'B',
  JSON.stringify([rowA1.dataset.peerId, rowB1.dataset.peerId]));

// 2) 内容不变时反复轮询：节点引用必须不变（否则 hover 会被清掉）
for (let i = 0; i < 5; i++) sandbox.renderPeers();
ok('反复轮询不重建节点（hover 不丢）',
  peersEl.children[0] === rowA1 && peersEl.children[1] === rowB1);

// 3) 行内内容变了（改名）：只换该行的节点，另一行保持原引用
//    注意 conversations() 把 state.peers 里的设备一律视为在线，离线行只来自 threads，
//    所以这里用改名（进入 peerSig）而不是改 online 来触发签名变化。
setPeers([
  { id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true },
  { id: 'B', name: 'pc-b-renamed', ip: '10.0.0.2', online: true },
]);
sandbox.renderPeers();
ok('内容变化后行数不变（不留旧副本）', peersEl.children.length === 2, String(peersEl.children.length));
ok('未变化的行仍是原节点', peersEl.children[0] === rowA1);
ok('变化的行换了新节点', peersEl.children[1] !== rowB1);
ok('旧节点已从列表摘除', rowB1.parentNode === null);
ok('新节点排在正确位置', peersEl.children[1].dataset.peerId === 'B');

// 4) 行消失：节点被摘掉
setPeers([{ id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true }]);
sandbox.renderPeers();
ok('行消失后只剩一行', peersEl.children.length === 1, String(peersEl.children.length));
ok('消失的行已摘除', peersEl.children[0].dataset.peerId === 'A');

// 5) 顺序变化：节点搬动而不是重建
const rowA2 = peersEl.children[0];
setPeers([
  { id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true },
  { id: 'B', name: 'pc-b', ip: '10.0.0.2', online: true },
]);
sandbox.renderPeers();
const rowB2 = peersEl.children[1];
setPeers([
  { id: 'B', name: 'pc-b', ip: '10.0.0.2', online: true },
  { id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true },
]);
sandbox.renderPeers();
ok('顺序变化后节点被复用而非重建',
  peersEl.children[0] === rowB2 && peersEl.children[1] === rowA2,
  peersEl.children.map((c) => c.dataset.peerId).join(','));
ok('顺序变化后没有重复行', peersEl.children.length === 2, String(peersEl.children.length));

// 6) 离线行带「检测」按钮，在线行没有；无 IP 的离线行也没有。
//    离线行只能来自 threads（没有对应在线 peer）。
setPeers([]);
sandbox.threads = { C: { name: 'pc-c', ip: '10.0.0.3', messages: [] } };
sandbox.renderPeers();
const rowC = peersEl.children[0];
ok('离线会话渲染出来', !!rowC && rowC.dataset.peerId === 'C',
  rowC && rowC.dataset.peerId);
const hasCheck = rowC.childNodes.some((c) => c.className === 'peer-check');
ok('离线行渲染出检测按钮', hasCheck,
  JSON.stringify(rowC.childNodes.map((c) => c.className)));

sandbox.threads = { D: { name: 'pc-d', messages: [] } };
setPeers([]);
sandbox.renderPeers();
const rowD = peersEl.children[0];
const hasCheckD = rowD.childNodes.some((c) => c.className === 'peer-check');
ok('无 IP 的离线行不给检测入口', !hasCheckD,
  JSON.stringify(rowD.childNodes.map((c) => c.className)));

sandbox.threads = {};
setPeers([{ id: 'E', name: 'pc-e', ip: '10.0.0.5', online: true }]);
sandbox.renderPeers();
const rowE = peersEl.children[0];
ok('在线行没有检测按钮',
  !rowE.childNodes.some((c) => c.className === 'peer-check'),
  JSON.stringify(rowE.childNodes.map((c) => c.className)));

// 7) 在线计数只算 state.peers 里的设备
setPeers([
  { id: 'A', name: 'pc-a', ip: '10.0.0.1', online: true },
  { id: 'B', name: 'pc-b', ip: '10.0.0.2', online: true },
]);
sandbox.renderPeers();
ok('在线计数只算在线设备', peerCountEl.textContent === '2', peerCountEl.textContent);

for (const r of results) {
  console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
}
const bad = results.filter((r) => !r.pass).length;
console.log(`\n${results.length - bad}/${results.length} passed`);
process.exit(bad ? 1 : 0);