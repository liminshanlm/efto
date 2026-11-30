// ipmsg/ui.js —— 插件 UI（普通 webview）。
// 本机 Node 服务由 main 拉起；这里直接访问 127.0.0.1 的本地控制口，
// 轮询状态、发送消息、处理授权，并把聊天记录 / 信任列表存进插件 kv。
// 协议：服务只认查询串里的令牌，请求体用 text/plain 避免 CORS 预检。

(function () {
  'use strict';

  var statusEl = document.getElementById('status');
  var statusTextEl = document.getElementById('statusText');
  var selfInfoEl = document.getElementById('selfInfo');
  var errorEl = document.getElementById('error');
  var errorTextEl = document.getElementById('errorText');
  var retryBtnEl = document.getElementById('retryBtn');
  var probeFormEl = document.getElementById('probeForm');
  var probeIpEl = document.getElementById('probeIp');
  var probeResultEl = document.getElementById('probeResult');
  var requestBoxEl = document.getElementById('requests');
  var peersEl = document.getElementById('peers');
  var peerCountEl = document.getElementById('peerCount');
  var emptyPeersEl = document.getElementById('emptyPeers');
  var portInfoEl = document.getElementById('portInfo');
  var chatEmptyEl = document.getElementById('chatEmpty');
  var chatPaneEl = document.getElementById('chatPane');
  var chatNameEl = document.getElementById('chatName');
  var chatAddrEl = document.getElementById('chatAddr');
  var chatBadgeEl = document.getElementById('chatBadge');
  var probePeerBtnEl = document.getElementById('probePeerBtn');
  var messagesEl = document.getElementById('messages');
  var approvalEl = document.getElementById('approval');
  var approvalNameEl = document.getElementById('approvalName');
  var approveBtnEl = document.getElementById('approveBtn');
  var denyBtnEl = document.getElementById('denyBtn');
  var composerHintEl = document.getElementById('composerHint');
  var composerRowEl = document.getElementById('composerRow');
  var inputEl = document.getElementById('input');
  var sendBtnEl = document.getElementById('sendBtn');
  var fileBtnEl = document.getElementById('fileBtn');
  var toastEl = document.getElementById('toast');

  var svc = { state: 'waiting', port: 24251, token: '' };
  var localReady = false; // kv 里的信任列表必须先载入，之后才能 /init，否则会覆盖服务端状态
  var state = {
    running: false,
    port: 24250,
    downloads: '',
    self: null,
    peers: [],
    requests: [],
    error: '',
    unread: {}
  };
  var threads = {};
  var trusted = [];
  var approved = [];
  var selected = '';
  var live = {};
  var pollTimer = 0;
  var connecting = false;
  var connected = false;
  var failCount = 0;
  var toastTimer = 0;
  var lastSentText = '';
  var thumbs = {}; // 文件路径 -> data URL（空串表示取不到）
  var thumbPending = {};

  function errText(e) {
    return e && e.message ? e.message : String(e);
  }

  function toast(text) {
    toastEl.textContent = text;
    toastEl.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { toastEl.hidden = true; }, 2000);
  }

  function fmtTime(ts) {
    var d = new Date(Number(ts) || Date.now());
    var h = d.getHours();
    var m = d.getMinutes();
    return (h < 10 ? '0' : '') + h + ':' + (m < 10 ? '0' : '') + m;
  }

  // ---------------- kv（UI 侧是异步的） ----------------

  function kvGet(key) {
    return efto.kv.get(key).catch(function () { return null; });
  }

  function strList(v) {
    var out = [];
    if (Array.isArray(v)) {
      for (var i = 0; i < v.length; i++) {
        if (typeof v[i] === 'string' && v[i]) out.push(v[i]);
      }
    }
    return out;
  }

  function parseThreads(v) {
    var out = {};
    if (!v || typeof v !== 'object') return out;
    for (var id in v) {
      var t = v[id];
      if (!t || typeof t !== 'object' || !Array.isArray(t.messages)) continue;
      var list = [];
      for (var i = 0; i < t.messages.length; i++) {
        var m = t.messages[i];
        if (!m || (m.dir !== 'in' && m.dir !== 'out') || typeof m.text !== 'string') continue;
        var row = { dir: m.dir, text: m.text, ts: Number(m.ts) || 0, pending: !!m.pending };
        if (m.file && typeof m.file.path === 'string' && m.file.path) {
          row.file = {
            path: m.file.path,
            name: typeof m.file.name === 'string' && m.file.name ? m.file.name : '',
            size: Number(m.file.size) || 0
          };
        }
        list.push(row);
      }
      out[id] = {
        name: typeof t.name === 'string' && t.name ? t.name : id,
        ip: typeof t.ip === 'string' ? t.ip : '',
        messages: list
      };
      trimThread(out[id]);
    }
    return out;
  }

  function saveThreads() {
    efto.kv.set('threads', threads).catch(function () {});
  }

  function saveTrust() {
    efto.kv.set('trusted', trusted).catch(function () {});
    efto.kv.set('approved', approved).catch(function () {});
  }

  function loadLocal() {
    return Promise.all([kvGet('trusted'), kvGet('approved'), kvGet('threads')])
      .then(function (res) {
        trusted = strList(res[0]);
        approved = strList(res[1]);
        threads = parseThreads(res[2]);
      });
  }

  // ---------------- 本地控制口 ----------------

  function api(path, body) {
    if (!svc.token) return Promise.reject(new Error('服务尚未就绪'));
    var url = 'http://127.0.0.1:' + svc.port + path + '?t=' + encodeURIComponent(svc.token);
    var opts = { method: body ? 'POST' : 'GET', cache: 'no-store' };
    if (body) {
      opts.headers = { 'content-type': 'text/plain;charset=UTF-8' };
      opts.body = JSON.stringify(body);
    }
    return fetch(url, opts).then(function (res) {
      return res.text().then(function (text) {
        var data = null;
        try {
          data = text ? JSON.parse(text) : null;
        } catch (e) {
          data = null;
        }
        if (!res.ok || !data) {
          throw new Error((data && data.error) || ('HTTP ' + res.status));
        }
        return data;
      });
    });
  }

  function serviceError(e) {
    connected = false;
    connecting = false;
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = 0;
    }
    state.running = false;
    state.error = '消息服务不可用：' + errText(e) +
      '\n需要本机安装 Node，并在 设置 → 运行时 中配置 node.exe 后点“检测”；' +
      '另请确认 24250 / 24251 端口未被占用。';
    render();
  }

  function connect(attempt) {
    if (connected || connecting) return;
    connecting = true;
    api('/init', { trusted: trusted, approved: approved }).then(function () {
      connecting = false;
      connected = true;
      failCount = 0;
      state.running = true;
      state.error = '';
      render();
      poll();
      if (!pollTimer) pollTimer = setInterval(poll, 800);
    }).catch(function (e) {
      connecting = false;
      if (attempt < 15 && svc.state === 'ready') {
        setTimeout(function () {
          if (svc.state === 'ready' && !connected) connect(attempt + 1);
        }, 300);
      } else {
        serviceError(e);
      }
    });
  }

  function poll() {
    if (!connected) return;
    api('/status').then(function (st) {
      failCount = 0;
      state.running = !!st.running;
      state.error = '';
      apply(st);
      render();
    }).catch(function (e) {
      failCount++;
      if (failCount >= 5) serviceError(e);
    });
  }

  function restart() {
    connected = false;
    connecting = false;
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = 0;
    }
    svc.state = 'starting';
    state.running = false;
    state.error = '';
    render();
    efto.ipcMessage('restart', {}).catch(function () {});
  }

  // ---------------- 状态应用 ----------------

  function ensureThread(peerId, name) {
    var t = threads[peerId];
    if (!t) {
      t = threads[peerId] = { name: name || peerId, ip: '', messages: [] };
    } else if (name && t.name !== name) {
      t.name = name;
    }
    return t;
  }

  function trimThread(t) {
    if (t.messages.length > 200) t.messages.splice(0, t.messages.length - 200);
  }

  function apply(st) {
    state.self = st.self || state.self;
    state.port = st.port || state.port;
    state.downloads = st.downloads || state.downloads;
    state.peers = Array.isArray(st.peers) ? st.peers : [];
    state.requests = Array.isArray(st.requests) ? st.requests : [];

    var trustChanged = false;
    var ipChanged = false;
    var refreshed = {};
    var refreshedAny = false;

    for (var i = 0; i < state.peers.length; i++) {
      var p = state.peers[i];
      if (p.outboundOk && approved.indexOf(p.id) < 0) {
        approved.push(p.id);
        trustChanged = true;
      }
      if (p.allowed && trusted.indexOf(p.id) < 0) {
        trusted.push(p.id);
        trustChanged = true;
      }
      if (threads[p.id] && p.name) threads[p.id].name = p.name;
      // 记下最后一次已知 IP：掉线后「检测在线」只能靠它。
      if (p.ip && threads[p.id] && threads[p.id].ip !== p.ip) {
        threads[p.id].ip = p.ip;
        ipChanged = true;
      }
      if (p.outboundOk && threads[p.id]) {
        var msgs = threads[p.id].messages;
        for (var k = 0; k < msgs.length; k++) {
          if (msgs[k].dir === 'out' && msgs[k].pending) {
            msgs[k].pending = false;
            refreshed[p.id] = true;
          }
        }
      }
    }
    if (trustChanged) saveTrust();
    for (var rid in refreshed) refreshedAny = true;
    if (refreshedAny || ipChanged) saveThreads();

    var list = Array.isArray(st.messages) ? st.messages : [];
    var dirty = false;
    for (var j = 0; j < list.length; j++) {
      var m = list[j];
      if (!m || typeof m.text !== 'string') continue;
      var t = ensureThread(m.from, m.fromName);
      var entry = { dir: 'in', text: m.text, ts: Number(m.ts) || Date.now() };
      if (m.file && typeof m.file.path === 'string' && m.file.path) {
        entry.file = {
          path: m.file.path,
          name: typeof m.file.name === 'string' ? m.file.name : '',
          size: Number(m.file.size) || 0
        };
      }
      t.messages.push(entry);
      trimThread(t);
      if (selected !== m.from) state.unread[m.from] = (state.unread[m.from] || 0) + 1;
      dirty = true;
    }
    if (dirty) saveThreads();
  }

  // ---------------- 渲染 ----------------

  function refreshLive() {
    live = {};
    var list = state.peers || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i] && list[i].id) live[list[i].id] = list[i];
    }
  }

  function requestFor(peerId) {
    var list = state.requests || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i] && list[i].id === peerId) return list[i];
    }
    return null;
  }

  function conversations() {
    var out = [];
    var seen = {};
    var list = state.peers || [];
    for (var i = 0; i < list.length; i++) {
      var p = list[i];
      if (!p || !p.id) continue;
      seen[p.id] = true;
      out.push({ id: p.id, name: p.name || p.id, ip: p.ip || '', online: true, peer: p });
    }
    var offline = [];
    for (var id in threads) {
      if (seen[id]) continue;
      var t = threads[id];
      var last = t.messages.length ? t.messages[t.messages.length - 1].ts : 0;
      offline.push({ id: id, name: t.name || id, ip: t.ip || '', online: false, peer: null, last: last });
    }
    offline.sort(function (a, b) { return b.last - a.last; });
    return out.concat(offline);
  }

  function conversationOf(peerId) {
    if (live[peerId]) {
      return {
        id: peerId,
        name: live[peerId].name || peerId,
        ip: live[peerId].ip || '',
        online: true,
        peer: live[peerId]
      };
    }
    var t = threads[peerId];
    if (t) return { id: peerId, name: t.name || peerId, ip: t.ip || '', online: false, peer: null };
    return null;
  }

  function peerRow(c) {
    var li = document.createElement('li');
    li.className = 'peer' + (c.id === selected ? ' active' : '') + (c.online ? '' : ' offline');
    li.dataset.peerId = c.id;

    var dot = document.createElement('span');
    dot.className = 'dot';
    li.appendChild(dot);

    var main = document.createElement('span');
    main.className = 'peer-main';

    var name = document.createElement('span');
    name.className = 'peer-name';
    name.textContent = c.name;
    main.appendChild(name);

    var sub = document.createElement('span');
    sub.className = 'peer-sub';
    sub.textContent = c.online ? (c.ip || '在线') : (c.ip || '离线');
    main.appendChild(sub);
    li.appendChild(main);

    var tags = document.createElement('span');
    tags.className = 'peer-tags';

    if (requestFor(c.id)) {
      var tag = document.createElement('span');
      tag.className = 'tag warn';
      tag.textContent = '待你同意';
      tags.appendChild(tag);
    }
    var n = (state.unread || {})[c.id] || 0;
    if (n > 0) {
      var badge = document.createElement('span');
      badge.className = 'tag unread';
      badge.textContent = n > 99 ? '99+' : String(n);
      tags.appendChild(badge);
    }
    li.appendChild(tags);

    // 离线会话若记过最后一次 IP，给一个就地复检入口（hover 显形）。
    // 没有 IP 的历史会话不显示——不能凭空猜地址。
    if (!c.online && c.ip) {
      var check = document.createElement('button');
      check.type = 'button';
      check.className = 'peer-check';
      check.textContent = '检测';
      check.title = '按 IP ' + c.ip + ' 检测是否在线';
      check.addEventListener('click', function (id, ip) {
        return function (ev) {
          ev.stopPropagation();
          probeOffline(id, ip, check);
        };
      }(c.id, c.ip));
      li.appendChild(check);
    }

    li.addEventListener('click', function () { select(c.id); });
    return li;
  }

  // 每 800ms 一次轮询都会走到这里。整表重建会把鼠标 hover 状态清掉，
  // 而离线行的「检测」按钮正是靠 :hover 显形——那样按钮会闪烁、点不中。
  // 所以按行签名复用已有 DOM：签名没变就保留原节点，只调整顺序与增删。
  var peerRows = {}; // id -> { el, sig }

  function peerSig(c) {
    var req = requestFor(c.id) ? '1' : '0';
    var n = (state.unread || {})[c.id] || 0;
    return [c.name, c.ip, c.online ? '1' : '0', req, n].join('|');
  }

  function renderPeers() {
    refreshLive();
    var list = conversations();
    var next = {};

    for (var i = 0; i < list.length; i++) {
      var c = list[i];
      var sig = peerSig(c);
      var keep = peerRows[c.id];
      var el;
      if (keep && keep.sig === sig) {
        el = keep.el;
      } else {
        el = peerRow(c);
        // 内容变了要换新节点：旧节点必须就地摘掉，否则同一行会在列表里留一份副本。
        if (keep && keep.el.parentNode === peersEl) peersEl.removeChild(keep.el);
      }
      next[c.id] = { el: el, sig: sig };
      // 只在位置真的不同才搬动，避免无谓的 DOM 操作打乱 hover
      if (peersEl.children[i] !== el) {
        peersEl.insertBefore(el, peersEl.children[i] || null);
      }
    }

    for (var id in peerRows) {
      if (!next[id] && peerRows[id].el.parentNode === peersEl) {
        peersEl.removeChild(peerRows[id].el);
      }
    }
    peerRows = next;

    peerCountEl.textContent = String(Object.keys(live).length);
    emptyPeersEl.hidden = list.length > 0;
    if (svc.state === 'error') {
      emptyPeersEl.textContent = '消息服务未启动：需要本机安装 Node 并在 设置 → 运行时 中配置。';
    } else if (state.running) {
      emptyPeersEl.textContent = '正在发现同网段设备…若一直为空，可在上方按 IP 查询，或检查 Windows 防火墙是否允许 node.exe 访问专用网络。';
    } else {
      emptyPeersEl.textContent = '正在启动本机消息服务…';
    }
  }

  function renderRequests() {
    requestBoxEl.innerHTML = '';
    var list = state.requests || [];
    requestBoxEl.hidden = list.length === 0;
    for (var i = 0; i < list.length; i++) {
      var req = list[i];
      var row = document.createElement('div');
      row.className = 'request';

      var text = document.createElement('span');
      text.className = 'request-text';
      text.textContent = (req.name || req.id) + ' 请求与你通信';
      row.appendChild(text);

      var actions = document.createElement('span');
      actions.className = 'request-actions';

      var ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'btn mini primary';
      ok.textContent = '同意';
      ok.addEventListener('click', function (id) {
        return function () { doRespond(id, true); };
      }(req.id));
      actions.appendChild(ok);

      var no = document.createElement('button');
      no.type = 'button';
      no.className = 'btn mini danger';
      no.textContent = '拒绝';
      no.addEventListener('click', function (id) {
        return function () { doRespond(id, false); };
      }(req.id));
      actions.appendChild(no);

      row.appendChild(actions);
      requestBoxEl.appendChild(row);
    }
  }

  function badgeOf(c) {
    if (!c) return { text: '', cls: '' };
    if (!c.online) return { text: '离线', cls: 'off' };
    var p = c.peer || {};
    if (p.outboundOk && p.allowed) return { text: '已互信', cls: 'ok' };
    if (p.outboundOk) return { text: '可发送', cls: 'ok' };
    if (p.pending) return { text: '待你同意', cls: 'warn' };
    if (p.allowed) return { text: '可接收', cls: 'warn' };
    return { text: '未授权', cls: 'warn' };
  }

  function emptyLine(text) {
    var p = document.createElement('p');
    p.className = 'msg-empty';
    p.textContent = text;
    return p;
  }

  var IMAGE_EXT = /\.(png|jpe?g|webp|gif|bmp)$/i;

  function isImagePath(p) {
    return IMAGE_EXT.test(String(p || ''));
  }

  function fmtSize(n) {
    n = Number(n) || 0;
    if (n < 1024) return n + ' B';
    if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' KB';
    if (n < 1024 * 1024 * 1024) return (n / 1024 / 1024).toFixed(1) + ' MB';
    return (n / 1024 / 1024 / 1024).toFixed(2) + ' GB';
  }

  function baseName(p) {
    var s = String(p || '');
    var i = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
    return i >= 0 ? s.slice(i + 1) : s;
  }

  // 缩略图由 main 侧 efto.imagePreview 产出（宿主读盘并缩到 640px）。
  // 取不到就留空串，气泡退化成"只有文件名 + 操作项"。
  function ensureThumb(path) {
    if (!path || !isImagePath(path)) return;
    if (typeof thumbs[path] === 'string' || thumbPending[path]) return;
    thumbPending[path] = true;
    var requestId = path;
    efto.ipcMessage('thumb', { requestId: requestId, path: path }).catch(function () {
      delete thumbPending[path];
    });
  }

  function fileBlock(m) {
    var box = document.createElement('div');
    box.className = 'file-msg';

    var f = m.file;
    if (isImagePath(f.path)) {
      var img = document.createElement('img');
      img.className = 'file-thumb';
      img.dataset.filePath = f.path;
      img.alt = f.name || baseName(f.path);
      img.title = '点击在资源管理器中定位';
      var preview = thumbs[f.path];
      if (typeof preview === 'string' && preview) {
        img.src = preview;
        img.hidden = false;
      } else {
        img.hidden = true;
        ensureThumb(f.path);
      }
      img.addEventListener('click', function () { revealFile(f.path); });
      box.appendChild(img);
    }

    var info = document.createElement('div');
    info.className = 'file-info';

    var nameEl = document.createElement('div');
    nameEl.className = 'file-name';
    nameEl.textContent = f.name || baseName(f.path);
    nameEl.title = f.path;
    info.appendChild(nameEl);

    var pathEl = document.createElement('div');
    pathEl.className = 'file-path';
    pathEl.textContent = f.path + (f.size ? ' · ' + fmtSize(f.size) : '');
    pathEl.title = f.path;
    info.appendChild(pathEl);

    var actions = document.createElement('div');
    actions.className = 'file-actions';

    var copyBtn = document.createElement('button');
    copyBtn.type = 'button';
    copyBtn.className = 'btn mini';
    copyBtn.textContent = '复制路径';
    copyBtn.addEventListener('click', function () { copyPath(f.path); });
    actions.appendChild(copyBtn);

    var openBtn = document.createElement('button');
    openBtn.type = 'button';
    openBtn.className = 'btn mini';
    openBtn.textContent = '在资源管理器中打开';
    openBtn.addEventListener('click', function () { revealFile(f.path); });
    actions.appendChild(openBtn);

    info.appendChild(actions);
    box.appendChild(info);
    return box;
  }

  function copyPath(path) {
    if (!path) return;
    try {
      Promise.resolve(efto.copyText(path)).then(function () {
        toast('路径已复制');
      }, function (e) {
        toast('复制失败：' + errText(e));
      });
    } catch (e) {
      toast('复制失败：' + errText(e));
    }
  }

  function revealFile(path) {
    if (!path) return;
    try {
      Promise.resolve(efto.shellShowItemInFolder(path)).catch(function (e) {
        toast('无法定位文件：' + errText(e));
      });
    } catch (e) {
      toast('无法定位文件：' + errText(e));
    }
  }

  // 消息区的签名：内容没变就不重绘。轮询是 800ms 一次，整段重建会把用户正在读的位置
// 拽回底部、也会清掉正在选中的文字，所以必须按签名短路。
  var messagesSig = '';
  var messagesPeer = '';

  function currentMessagesSig(c) {
    var t = threads[c.id];
    // 在线状态也要进签名：空会话里"打招呼吧"和"对方当前离线"是两句不同的提示。
    var online = c.online ? '1' : '0';
    if (!t || !t.messages.length) return c.id + '|0|' + online;
    var last = t.messages[t.messages.length - 1];
    var pend = 0;
    for (var i = 0; i < t.messages.length; i++) if (t.messages[i].pending) pend++;
    return [c.id, t.messages.length, last.ts, pend, online].join('|');
  }

  function renderMessages(c) {
    var t = threads[c.id] || { messages: [] };
    var sig = currentMessagesSig(c);
    if (sig === messagesSig) return;

    // 切到另一个会话时，滚动位置要跳到最新一条，而不是沿用上一个会话的偏移。
    var sameThread = messagesPeer === c.id;
    var atBottom = !sameThread ||
      messagesEl.scrollHeight - messagesEl.scrollTop - messagesEl.clientHeight < 24;
    var keepTop = messagesEl.scrollTop;
    messagesSig = sig;
    messagesPeer = c.id;

    messagesEl.innerHTML = '';
    if (!t.messages.length) {
      messagesEl.appendChild(emptyLine(c.online
        ? '还没有消息，打个招呼吧。'
        : '对方当前离线，历史消息仍保留在这里。'));
      return;
    }
    for (var i = 0; i < t.messages.length; i++) {
      var m = t.messages[i];
      var row = document.createElement('div');
      row.className = 'msg ' + (m.dir === 'in' ? 'in' : 'out');

      var bubble = document.createElement('div');
      bubble.className = 'bubble' + (m.file ? ' has-file' : '');
      if (m.file) {
        bubble.appendChild(fileBlock(m));
      } else {
        var text = document.createElement('div');
        text.className = 'bubble-text';
        text.textContent = m.text;
        bubble.appendChild(text);
      }
      row.appendChild(bubble);

      var meta = document.createElement('div');
      meta.className = 'msg-meta';
      meta.textContent = fmtTime(m.ts) + (m.pending ? ' · 待对方同意' : '');
      row.appendChild(meta);

      messagesEl.appendChild(row);
    }
    if (atBottom) messagesEl.scrollTop = messagesEl.scrollHeight;
    else messagesEl.scrollTop = keepTop;
  }

  // 缩略图回来时只把对应那张图补上，不整段重绘——否则滚动位置与文字选区都会被清掉。
  function applyThumb(path, preview) {
    var list = messagesEl.querySelectorAll('.file-thumb');
    for (var i = 0; i < list.length; i++) {
      var img = list[i];
      if (img.dataset.filePath !== path) continue;
      if (preview) {
        img.src = preview;
        img.hidden = false;
      }
    }
  }

  function renderChat() {
    var c = selected ? conversationOf(selected) : null;
    if (!c) {
      chatEmptyEl.hidden = false;
      chatPaneEl.hidden = true;
      return;
    }
    chatEmptyEl.hidden = true;
    chatPaneEl.hidden = false;

    chatNameEl.textContent = c.name;
    chatAddrEl.textContent = c.online ? (c.ip || '') : (c.ip ? c.ip + ' · 离线' : '离线');
    var badge = badgeOf(c);
    chatBadgeEl.textContent = badge.text;
    chatBadgeEl.className = 'badge ' + badge.cls;

    // 离线且有最后一次 IP 时给一个复检入口；在线时不需要。
    var canProbe = !c.online && !!c.ip;
    probePeerBtnEl.hidden = !canProbe;
    if (canProbe) probePeerBtnEl.title = '按 IP ' + c.ip + ' 检测是否在线';

    var pendingReq = c.peer && c.peer.pending;
    approvalEl.hidden = !pendingReq;
    composerRowEl.hidden = !!pendingReq;
    if (pendingReq) {
      approvalNameEl.textContent = c.name;
    } else {
      var hint = '';
      if (!c.online) {
        hint = c.ip
          ? '对方当前不在线，消息暂时发不出去；可点上方「检测在线」按 ' + c.ip + ' 复检。'
          : '对方当前不在线，消息暂时发不出去。';
      } else if (!c.peer.outboundOk) {
        hint = '首次发送需要对方同意，消息会暂存并在对方同意后自动发出。';
      }
      composerHintEl.textContent = hint;
      composerHintEl.hidden = !hint;
    }

    renderMessages(c);
  }

  function renderStatus() {
    var on = svc.state === 'ready' && state.running;
    statusEl.dataset.state = on ? 'on' : 'off';
    if (svc.state === 'starting') statusTextEl.textContent = '正在启动';
    else if (svc.state === 'error') statusTextEl.textContent = '需要 Node';
    else statusTextEl.textContent = on ? ('已启动 · ' + state.port) : '未启动';

    var self = state.self || {};
    if (self.name || self.ip) {
      selfInfoEl.textContent = (self.name || '') + (self.ip ? ' · ' + self.ip : '');
      selfInfoEl.title = self.id ? ('标识：' + self.id) : '';
      selfInfoEl.hidden = false;
    } else {
      selfInfoEl.hidden = true;
    }

    portInfoEl.textContent = state.running ? ('监听端口 ' + state.port) : '';
    portInfoEl.title = state.running && state.downloads ? ('收到的文件保存到：' + state.downloads) : '';
    errorTextEl.textContent = state.error || '';
    errorEl.hidden = !state.error;
    retryBtnEl.hidden = !(svc.state === 'error' || (state.error && !connected));
  }

  function render() {
    renderStatus();
    renderPeers();
    renderRequests();
    renderChat();
  }

  // ---------------- 交互 ----------------

  function select(peerId) {
    selected = peerId;
    if (state.unread) state.unread[peerId] = 0;
    renderPeers();
    renderChat();
    inputEl.focus();
  }

  function sendText() {
    var text = inputEl.value.trim();
    if (!selected) {
      toast('请先选择联系人');
      return;
    }
    if (!text) return;
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    lastSentText = text;
    inputEl.value = '';
    var peerId = selected;
    api('/send', { peerId: peerId, text: text }).then(function (r) {
      if (!r.ok) {
        toast('发送失败：' + (r.error || '未知错误'));
        if (!inputEl.value) inputEl.value = lastSentText;
        return;
      }
      var t = ensureThread(peerId);
      t.messages.push({ dir: 'out', text: text, ts: Date.now(), pending: !!r.pending });
      trimThread(t);
      saveThreads();
      renderChat();
      if (r.pending) toast('对方尚未同意，消息已暂存');
      poll();
    }).catch(function (e) {
      toast('发送失败：' + errText(e));
      if (!inputEl.value) inputEl.value = lastSentText;
    });
  }

  function doProbe() {
    var ip = probeIpEl.value.trim();
    if (!ip) return;
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    probeResultEl.hidden = false;
    probeResultEl.className = 'probe-result';
    probeResultEl.textContent = '正在查询 ' + ip + '…';
    api('/probe', { ip: ip }).then(function (r) {
      if (!r.ok) {
        probeResultEl.textContent = r.error || '查询失败';
        return;
      }
      var p = r.peer || {};
      probeResultEl.className = 'probe-result ok';
      probeResultEl.textContent = (p.name || p.id) + ' 在线 · ' + (p.addr || ip);
      poll();
    }).catch(function (e) {
      probeResultEl.textContent = '查询失败：' + errText(e);
    });
  }

  function sendFiles(peerId, paths, index, onDone) {
    if (index >= paths.length) {
      fileBtnEl.disabled = false;
      fileBtnEl.textContent = '文件';
      if (onDone) onDone();
      return;
    }
    var full = paths[index];
    var name = full.split(/[\\/]/).pop() || full;
    api('/sendfile', { peerId: peerId, path: full }).then(function (r) {
      if (!r.ok) {
        toast('发送文件失败：' + (r.error || '未知错误'));
        fileBtnEl.disabled = false;
        fileBtnEl.textContent = '文件';
        if (onDone) onDone();
        return;
      }
      var t = ensureThread(peerId);
      t.messages.push({
        dir: 'out',
        text: '文件：' + name,
        file: { path: full, name: name, size: 0 },
        ts: Date.now(),
        pending: !!r.pending
      });
      trimThread(t);
      saveThreads();
      renderChat();
      if (r.pending) toast('对方尚未同意，文件已暂存');
      poll();
      sendFiles(peerId, paths, index + 1, onDone);
    }).catch(function (e) {
      toast('发送文件失败：' + errText(e));
      fileBtnEl.disabled = false;
      fileBtnEl.textContent = '文件';
      if (onDone) onDone();
    });
  }

  // 离线会话按最后一次已知 IP 复检。成功时服务端会把这个 peer 重新写回 peers，
  // 下一次 poll 就回到在线列表，因此这里只负责把结果说清楚。
  function probeOffline(peerId, ip, btnEl) {
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    if (btnEl) {
      btnEl.disabled = true;
      btnEl.textContent = '检测中…';
    }
    api('/probe', { ip: ip }).then(function (r) {
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = '检测';
      }
      if (!r.ok) {
        toast(r.error || '检测失败');
        return;
      }
      var p = r.peer || {};
      var t = ensureThread(peerId);
      if (p.name) t.name = p.name;
      if (p.ip) t.ip = p.ip;
      if (p.id && p.id !== peerId) {
        // 同 IP 换了机器（或 hostname 变了）：把会话迁到新标识下，历史消息跟着走。
        threads[p.id] = threads[p.id] || { name: t.name, ip: t.ip, messages: [] };
        threads[p.id].messages = threads[p.id].messages.concat(t.messages);
        threads[p.id].name = t.name;
        threads[p.id].ip = t.ip;
        trimThread(threads[p.id]);
        delete threads[peerId];
        if (selected === peerId) selected = p.id;
        if (state.unread[peerId]) {
          state.unread[p.id] = (state.unread[p.id] || 0) + state.unread[peerId];
          delete state.unread[peerId];
        }
        peerId = p.id;
      }
      saveThreads();
      toast((p.name || p.id) + ' 已在线');
      poll();
    }).catch(function (e) {
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = '检测';
      }
      toast('检测失败：' + errText(e));
    });
  }

  // ---------------- 粘贴图片 / 文件 ----------------

  var pasteBusy = false;
  var pasteBusyId = '';
  var pasteTimer = 0;

  function clipboardHasFiles(dt) {
    var types = (dt && dt.types) || [];
    for (var i = 0; i < types.length; i++) {
      if (types[i] === 'Files') return true;
    }
    return false;
  }

  function clipboardHasImage(dt) {
    var items = (dt && dt.items) || [];
    for (var i = 0; i < items.length; i++) {
      var it = items[i];
      if (it && it.kind === 'file' && it.type && it.type.indexOf('image/') === 0) return true;
    }
    return false;
  }

  // 粘贴入口：位图交给宿主 efto.pasteImage 落盘，文件列表由服务端经 PowerShell 读
  // CF_HDROP（webview 拿不到资源管理器复制出来的真实路径）。
  function doPaste(dt) {
    if (!selected) {
      toast('请先选择联系人');
      return;
    }
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    if (pasteBusy) return;
    pasteBusy = true;
    // main 回复丢失（插件窗口被关、宿主忙）时不能让粘贴永久卡死：超时后放行。
    clearTimeout(pasteTimer);
    pasteTimer = setTimeout(function () {
      pasteBusy = false;
      pasteBusyId = '';
    }, 20000);

    var peerId = selected;
    var files = clipboardHasFiles(dt);
    var image = !files && clipboardHasImage(dt);

    function done() {
      pasteBusy = false;
      clearTimeout(pasteTimer);
    }

    if (image) {
      var reqId = 'clip-' + Date.now();
      pasteBusyId = reqId;
      efto.ipcMessage('clip-image', { requestId: reqId }).catch(function (e) {
        done();
        toast('粘贴图片失败：' + errText(e));
      });
      return;
    }

    if (!files) {
      done();
      return;
    }

    api('/clipboard', {}).then(function (r) {
      if (!r.ok) {
        done();
        toast(r.error || '读取剪贴板失败');
        return;
      }
      var paths = r.files || [];
      if (r.missing && r.missing.length) {
        toast('剪贴板里有 ' + r.missing.length + ' 个文件已不存在，已跳过');
      }
      if (!paths.length) {
        done();
        if (!(r.missing && r.missing.length)) toast('剪贴板里没有可发送的文件');
        return;
      }
      sendFiles(peerId, paths, 0, done);
    }).catch(function (e) {
      done();
      toast('读取剪贴板失败：' + errText(e));
    });
  }

  efto.onMessage('clip-image', function (data) {
    if (!data || data.requestId !== pasteBusyId) return;
    pasteBusyId = '';
    pasteBusy = false;
    clearTimeout(pasteTimer);
    if (data.error) {
      toast('粘贴图片失败：' + data.error);
      return;
    }
    if (!data.path) {
      toast('剪贴板里没有图片');
      return;
    }
    if (!selected) {
      toast('请先选择联系人');
      return;
    }
    sendFiles(selected, [data.path], 0, function () {});
  });

  efto.onMessage('thumb', function (data) {
    if (!data || !data.path) return;
    delete thumbPending[data.path];
    thumbs[data.path] = typeof data.preview === 'string' ? data.preview : '';
    // 只把对应那张图补上，不整段重绘——轮询之外的重绘会清掉滚动位置与文字选区。
    applyThumb(data.path, thumbs[data.path]);
  });

  function sendFile() {
    if (!selected) {
      toast('请先选择联系人');
      return;
    }
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    if (typeof efto.pickFiles !== 'function') {
      toast('当前宿主不支持选择文件');
      return;
    }
    var peerId = selected;
    efto.pickFiles().then(function (paths) {
      if (!paths || !paths.length) return;
      fileBtnEl.disabled = true;
      fileBtnEl.textContent = '发送中…';
      sendFiles(peerId, paths, 0);
    }).catch(function (e) {
      toast('选择文件失败：' + errText(e));
    });
  }

  function doRespond(peerId, accept) {
    if (!connected) {
      toast('消息服务尚未启动');
      return;
    }
    api('/respond', { peerId: peerId, accept: accept }).then(function (r) {
      if (!r.ok) {
        toast('处理请求失败：' + (r.error || '未知错误'));
        return;
      }
      var idx = trusted.indexOf(peerId);
      if (accept) {
        if (idx < 0) trusted.push(peerId);
      } else if (idx >= 0) {
        trusted.splice(idx, 1);
      }
      saveTrust();
      if (accept) toast(r.offline ? '已同意；对方当前离线，上线后会重试' : '已同意接收');
      else toast('已拒绝');
      poll();
    }).catch(function (e) {
      toast('处理请求失败：' + errText(e));
    });
  }

  sendBtnEl.addEventListener('click', sendText);
  fileBtnEl.addEventListener('click', sendFile);

  probeFormEl.addEventListener('submit', function (ev) {
    ev.preventDefault();
    doProbe();
  });

  inputEl.addEventListener('keydown', function (ev) {
    if (ev.key === 'Enter' && !ev.shiftKey && !ev.isComposing) {
      ev.preventDefault();
      sendText();
    }
  });

  // Ctrl+V：只有剪贴板里确实是文件或位图才拦截，纯文本保留 textarea 的默认粘贴。
  // 监听挂在输入框上而不是 document：侧栏的 IP 输入框里粘贴文件不该被当成发文件。
  inputEl.addEventListener('paste', function (ev) {
    var dt = ev.clipboardData;
    if (!clipboardHasFiles(dt) && !clipboardHasImage(dt)) return;
    ev.preventDefault();
    doPaste(dt);
  });

  probePeerBtnEl.addEventListener('click', function () {
    var c = selected ? conversationOf(selected) : null;
    if (c && !c.online && c.ip) probeOffline(c.id, c.ip, null);
  });

  approveBtnEl.addEventListener('click', function () {
    if (selected) doRespond(selected, true);
  });
  denyBtnEl.addEventListener('click', function () {
    if (selected) doRespond(selected, false);
  });

  retryBtnEl.addEventListener('click', restart);

  efto.onMessage('svc', function (info) {
    if (!info) return;
    svc.state = info.state || 'waiting';
    svc.port = info.port || 24251;
    svc.token = info.token || svc.token;

    if (svc.state === 'ready') {
      failCount = 0;
      if (connected) poll();
      else if (localReady) connect(0);
      render();
    } else if (svc.state === 'error') {
      serviceError(new Error(info.error || 'Node 服务启动失败'));
    } else {
      state.running = false;
      state.error = '';
      render();
    }
  });

  // UI 关闭时通知服务退出；main 不再重复发停止请求，避免「刚关就重开」抢跑。
  window.addEventListener('pagehide', function () {
    if (!connected || !svc.token) return;
    try {
      navigator.sendBeacon('http://127.0.0.1:' + svc.port + '/stop?t=' + encodeURIComponent(svc.token));
    } catch (e) { /* 服务可能已经退出 */ }
  });

  loadLocal().then(function () {
    localReady = true;
    render();
    if (svc.state === 'ready' && !connected) connect(0);
    efto.ipcMessage('init', {}).catch(function () {});
  });
})();
