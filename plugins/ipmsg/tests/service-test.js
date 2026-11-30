'use strict';

// ipmsg/tests/service-test.js —— 真起 service.js，验证本次增强涉及的服务端契约：
//   1) /clipboard 要么给出文件列表、要么明确报错（"不许静默成功"）
//   2) /probe 能把只监听 TCP、不广播的对端识别成在线设备（离线复检的数据通路）
//   3) 收文件回执带结构化 file {path,name,size}，且原有文本仍含保存路径
//
// 真实端口 24250/24251 可能被正在运行的插件占用，所以把 service.js 复制到临时目录、
// 把端口整体 +100、把收件目录改到临时目录后再跑。被测逻辑与生产代码同一份。

const fs = require('fs');
const os = require('os');
const path = require('path');
const net = require('net');
const http = require('http');
const { spawn } = require('child_process');

const pluginDir = path.resolve(__dirname, '..');
// 运行目录放系统临时目录：插件目录在部分环境（沙箱 / 只读安装位置）不可写。
const runDir = path.join(os.tmpdir(), 'ipmsg-svc-test-run');
const downloadDir = path.join(os.tmpdir(), 'ipmsg-svc-test-downloads');
const CONTROL_PORT = 24351;
const TCP_PORT = 24350;
const PEER_PORT = 24399;
const TOKEN = 'test-' + Date.now();

const results = [];
function ok(label, cond, detail) {
  results.push({ label, pass: !!cond, detail: detail || '' });
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function prepare() {
  fs.rmSync(runDir, { recursive: true, force: true });
  fs.rmSync(downloadDir, { recursive: true, force: true });
  fs.mkdirSync(runDir, { recursive: true });
  fs.copyFileSync(path.join(pluginDir, 'clip.ps1'), path.join(runDir, 'clip.ps1'));
  const src = fs
    .readFileSync(path.join(pluginDir, 'service.js'), 'utf8')
    .replace('var UDP_PORT = 24250;', 'var UDP_PORT = ' + TCP_PORT + ';')
    .replace('var TCP_PORT = 24250;', 'var TCP_PORT = ' + TCP_PORT + ';')
    .replace('var HTTP_PORT = 24251;', 'var HTTP_PORT = ' + CONTROL_PORT + ';')
    .replace(
      "var DOWNLOAD_DIR = path.join(os.homedir(), 'Downloads', 'efto-ipmsg');",
      'var DOWNLOAD_DIR = ' + JSON.stringify(downloadDir) + ';'
    );
  const patched = src.includes('var HTTP_PORT = ' + CONTROL_PORT + ';') &&
    src.includes(JSON.stringify(downloadDir));
  fs.writeFileSync(path.join(runDir, 'service.js'), src);
  return patched;
}

function api(method, p, body) {
  return new Promise((resolve, reject) => {
    const data = body ? JSON.stringify(body) : null;
    const req = http.request(
      {
        host: '127.0.0.1',
        port: CONTROL_PORT,
        path: p + '?t=' + encodeURIComponent(TOKEN),
        method,
        headers: data ? { 'content-type': 'text/plain;charset=UTF-8' } : {},
      },
      (res) => {
        let buf = '';
        res.setEncoding('utf8');
        res.on('data', (c) => { buf += c; });
        res.on('end', () => {
          let parsed = null;
          try { parsed = buf ? JSON.parse(buf) : null; } catch (e) { parsed = null; }
          resolve({ status: res.statusCode, data: parsed });
        });
      }
    );
    req.on('error', reject);
    if (data) req.write(data);
    req.end();
  });
}

// 模拟对端：只监听 TCP、不广播，因此只能被 /probe 发现——正是离线复检的场景。
const peerId = 'test-peer-' + process.pid;
const received = { msgs: [], files: [] };

function startPeer() {
  return new Promise((resolve) => {
    const srv = net.createServer((socket) => {
      let buf = Buffer.alloc(0);
      let rx = null;
      socket.setNoDelay(true);
      socket.on('data', (chunk) => {
        if (rx) {
          rx.chunks.push(chunk);
          rx.got += chunk.length;
          if (rx.got >= rx.size) {
            received.files.push({ name: rx.name, size: rx.got });
            rx = null;
            socket.end(JSON.stringify({ ok: true, saved: 'peer-saved' }) + '\n');
          }
          return;
        }
        buf = Buffer.concat([buf, chunk]);
        const i = buf.indexOf(10);
        if (i < 0) return;
        const line = buf.slice(0, i).toString('utf8');
        buf = buf.slice(i + 1);
        let msg;
        try {
          msg = JSON.parse(line);
        } catch (e) {
          return socket.end(JSON.stringify({ ok: false, error: 'bad_json' }) + '\n');
        }
        if (msg.type === 'hello') {
          return socket.end(JSON.stringify({ ok: true, id: peerId, name: 'test-peer' }) + '\n');
        }
        if (msg.type === 'request') {
          return socket.end(JSON.stringify({ ok: true, allowed: true }) + '\n');
        }
        if (msg.type === 'msg') {
          received.msgs.push(msg.text);
          return socket.end(JSON.stringify({ ok: true }) + '\n');
        }
        if (msg.type === 'approve') {
          return socket.end(JSON.stringify({ ok: true }) + '\n');
        }
        if (msg.type === 'file-offer') {
          rx = { name: msg.name, size: Number(msg.size), chunks: [], got: 0 };
          socket.write(JSON.stringify({ ok: true, accept: true }) + '\n');
          return;
        }
        return socket.end(JSON.stringify({ ok: false, error: 'unknown_type' }) + '\n');
      });
      socket.on('error', () => {});
    });
    srv.listen(PEER_PORT, '127.0.0.1', () => resolve(srv));
  });
}

function sendFileFromPeer(payload, name) {
  return new Promise((resolve) => {
    const sock = net.connect({ host: '127.0.0.1', port: TCP_PORT });
    let stage = 'offer';
    let buf = '';
    sock.setEncoding('utf8');
    sock.on('connect', () => {
      sock.write(JSON.stringify({
        efto_ipmsg: 1, id: peerId, name: 'test-peer', port: PEER_PORT,
        type: 'file-offer', name: name, size: payload.length
      }) + '\n');
    });
    sock.on('data', (c) => {
      buf += c;
      if (stage === 'offer' && buf.indexOf('\n') >= 0) {
        stage = 'data';
        sock.write(payload);
      } else if (stage === 'data' && buf.indexOf('\n') >= 0) {
        sock.end();
        resolve();
      }
    });
    sock.on('error', () => resolve());
  });
}

function finish(svc, peerSrv) {
  try { if (svc) svc.kill(); } catch (e) { /* 已退出 */ }
  try { if (peerSrv) peerSrv.close(); } catch (e) { /* 已关闭 */ }
  try { fs.rmSync(runDir, { recursive: true, force: true }); } catch (e) { /* 忽略 */ }
  try { fs.rmSync(downloadDir, { recursive: true, force: true }); } catch (e) { /* 忽略 */ }
  for (const r of results) {
    console.log((r.pass ? 'PASS  ' : 'FAIL  ') + r.label + (r.pass ? '' : '  ← ' + r.detail));
  }
  const bad = results.filter((r) => !r.pass).length;
  console.log(`\n${results.length - bad}/${results.length} passed`);
  process.exit(bad ? 1 : 0);
}

(async function () {
  ok('service.js 端口与收件目录已改写', prepare());

  const peerSrv = await startPeer();
  const logFile = path.join(os.tmpdir(), 'ipmsg-service-test.log');
  const out = fs.openSync(logFile, 'w');
  const svc = spawn(process.execPath, [path.join(runDir, 'service.js'), TOKEN], {
    cwd: runDir,
    stdio: ['ignore', out, out],
  });

  let up = false;
  for (let i = 0; i < 80; i++) {
    try {
      const r = await api('GET', '/status');
      if (r.data && r.data.running) { up = true; break; }
    } catch (e) { /* 还没起来 */ }
    await sleep(120);
  }
  ok('服务启动并能响应 /status', up);
  if (!up) return finish(svc, peerSrv);

  // 1) /clipboard：真实环境下应给文件列表；沙箱禁止子进程时应明确报错。
  const clip = await api('POST', '/clipboard', {});
  const clipOk = clip.data && clip.data.ok === true && Array.isArray(clip.data.files) && !clip.data.error;
  const clipFail = clip.data && clip.data.ok === false && !!clip.data.error;
  ok('/clipboard 要么给文件列表、要么明确报错', clipOk || clipFail, JSON.stringify(clip.data));

  // 2) 离线复检：对端不广播 → 不在 peers；/probe 后出现在线
  const st0 = await api('GET', '/status');
  ok('/status 给 peers 数组', !!st0.data && Array.isArray(st0.data.peers),
    JSON.stringify(st0.data && Object.keys(st0.data)));
  const offlineBefore = st0.data.peers.every((p) => p.id !== peerId);

  const probe = await api('POST', '/probe', { ip: '127.0.0.1', port: PEER_PORT });
  ok('/probe 成功识别对端', !!probe.data && probe.data.ok === true, JSON.stringify(probe.data));
  ok('/probe 回 peer.id/name/ip/addr', !!probe.data && probe.data.peer &&
    probe.data.peer.id === peerId && probe.data.peer.name === 'test-peer' &&
    probe.data.peer.ip === '127.0.0.1' && probe.data.peer.addr === '127.0.0.1:' + PEER_PORT,
    JSON.stringify(probe.data && probe.data.peer));

  const st1 = await api('GET', '/status');
  const back = st1.data.peers.find((p) => p.id === peerId);
  ok('复检后对端回到 peers 且 online', !!back && back.online === true, JSON.stringify(back));
  ok('复检前对端确实不在 peers（承认它靠 /probe 才被发现）', offlineBefore, String(offlineBefore));

  // 非法 IP 要明确报错
  const bad = await api('POST', '/probe', { ip: '999.1.1.1' });
  ok('非法 IP 明确报错', bad.data && bad.data.ok === false, JSON.stringify(bad.data));

  // 3) 收文件回执带结构化 file
  await api('POST', '/init', { trusted: [peerId], approved: [peerId] });
  const payload = Buffer.from('ipmsg-file-payload');
  await sendFileFromPeer(payload, 'test-send.txt');
  await sleep(400);

  const st2 = await api('GET', '/status');
  const withFile = (st2.data.messages || []).find((m) => m.file);
  ok('收文件回执带 file 字段', !!withFile, JSON.stringify(st2.data.messages));
  ok('file.path 落在下载目录', !!withFile && withFile.file.path.indexOf(downloadDir) === 0,
    withFile && withFile.file.path);
  ok('file.name 与声明一致', !!withFile && withFile.file.name === 'test-send.txt',
    withFile && withFile.file.name);
  ok('file.size 与声明一致', !!withFile && withFile.file.size === payload.length,
    withFile && String(withFile.file.size) + ' vs ' + payload.length);
  ok('回执文本仍含保存路径', !!withFile && withFile.text.indexOf(withFile.file.path) >= 0,
    withFile && withFile.text);
  ok('落盘内容与发送字节一致',
    !!withFile && fs.existsSync(withFile.file.path) &&
    Buffer.compare(fs.readFileSync(withFile.file.path), payload) === 0,
    withFile && withFile.file.path);

  finish(svc, peerSrv);
})();