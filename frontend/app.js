// efto 主窗口逻辑。不使用任何打包器与 npm 依赖：
// IPC 直接走 Tauri 注入到每个 webview 的 __TAURI_INTERNALS__。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var q = document.getElementById('q');
  var list = document.getElementById('results');
  var empty = document.getElementById('empty');
  var status = document.getElementById('status');
  var toastEl = document.getElementById('toast');

  // i18n.js 可能因静态资源缺失而没加载：用兜底实现保证界面仍可用
  var i18n = window.eftoI18n || {
    t: function (k, fb) { return fb != null ? fb : k; },
    tf: function (k, vars, fb) { return fb != null ? fb : k; },
    ready: Promise.resolve(null)
  };
  function T(key, fallback) { return i18n.t(key, fallback); }
  function TF(key, vars, fallback) { return i18n.tf(key, vars, fallback); }

  var hits = [];
  var active = 0;
  var timer = null;
  var busy = false;
  // 性能探针：只有宿主给了会话编号（探针开启）才上报，只发分段名与毫秒数，绝不带查询词。
  var perfSession = null;
  var inputPerfAt = 0;
  function perfReport(name, ms) {
    if (!perfSession || !isFinite(ms) || ms < 0) return;
    invoke('perf_report', { session: perfSession, name: name, ms: ms }).catch(function () {});
  }
  // 查询代次闸门：输入变化让旧请求/旧结果/旧行失效，Enter 复用同代在途请求。
  var Gate = window.EftoQueryGate || {
    createSearchGate: function () {
      return {
        token: function () { return { gen: 0, req: 0 }; },
        bumpQuery: function () {}, invalidateRequests: function () {},
        begin: function () { return { reused: false }; },
        succeed: function () { return { accepted: true, run: false }; },
        fail: function () { return { accepted: true, run: false }; },
        pend: function () { return false; }, adoptHits: function () {},
        isFresh: function () { return true; }, canFallback: function () { return false; },
        isStaleRow: function () { return false; }, acceptFile: function () { return false; },
        isCurrent: function () { return true; }, gen: function () { return 0; },
        hitsGen: function () { return 0; }
      };
    },
    enterBlockedByIme: function () { return false; },
    appendFileHits: function (b, e, a) { return { hits: b.concat(e || []), active: a, changed: true }; }
  };
  var gate = Gate.createSearchGate();
  // 窗口操作二级菜单：点「平铺窗口」后，结果列表换成窗口操作项
  var windowOpsActive = false;
  // 文件检索单独防抖/作废：es 是子进程，晚到的结果只补在应用条目后面
  var fileTimer = null;
  var fileSeq = 0;
  // 默认面板分组标题（后端只给 group id）
  function groupLabel(g) {
    return T('main.group.' + g, g);
  }
  // 常用工具的图标：内联 SVG，离线可用且跟随当前主题色
  var TOOL_ICONS = {
    screenshot:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M4 8.5V6a2 2 0 0 1 2-2h2.5M15.5 4H18a2 2 0 0 1 2 2v2.5M20 15.5V18a2 2 0 0 1-2 2h-2.5M8.5 20H6a2 2 0 0 1-2-2v-2.5"/>' +
      '<circle cx="12" cy="12" r="3.2"/></svg>',
    clipboard:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<rect x="6" y="5" width="12" height="15.5" rx="2"/>' +
      '<path d="M9.5 5V3.6h5V5"/><path d="M9.5 10.5h5M9.5 14h5M9.5 17.5h3"/></svg>',
    lock_screen:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<rect x="4.5" y="10.5" width="15" height="9.5" rx="2"/>' +
      '<path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/><circle cx="12" cy="15.2" r="1.2"/></svg>',
    tile_windows:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<rect x="3.5" y="4" width="7.5" height="7" rx="1.4"/>' +
      '<rect x="13" y="4" width="7.5" height="7" rx="1.4"/>' +
      '<rect x="3.5" y="13" width="7.5" height="7" rx="1.4"/>' +
      '<rect x="13" y="13" width="7.5" height="7" rx="1.4"/></svg>',
    shortcut_guide:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<rect x="3" y="6" width="18" height="12" rx="2.2"/>' +
      '<path d="M6.5 10h.01M10 10h.01M13.5 10h.01M17 10h.01M7.5 13.5h9"/></svg>',
    snippets:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M7 4.5h7.5L19 9v10.5a1.5 1.5 0 0 1-1.5 1.5h-10A1.5 1.5 0 0 1 6 19.5v-14A1 1 0 0 1 7 4.5Z"/>' +
      '<path d="M14 4.5V9h4.5M9 13h6M9 16.5h4"/></svg>',
    file_buffer:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M4 7.5h6l1.6 2H20v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-11Z"/>' +
      '<path d="M12 12.5v5M9.6 15h4.8"/></svg>',
    color_picker:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M14.8 4.4l4.8 4.8M12.9 6.3l4.8 4.8M4.2 19.8l3.2-.7 9.1-9.1a2.1 2.1 0 0 0 0-3l-1.4-1.4a2.1 2.1 0 0 0-3 0l-9.1 9.1-.8 5.1Z"/></svg>',
    sticky_note:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M5 4.5h14v10.2L13.7 20H5V4.5Z"/>' +
      '<path d="M19 14.7h-5.3V20"/><path d="M8 9h8M8 12.5h5"/></svg>',
    system_status:
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="M3.5 17.5h4.2l2.6-8.4 3.1 12 2.4-7.2 1.8 3.6h3.9"/></svg>'
  };
  // 系统图标缓存：path -> data URL，null 表示这次没取到（未到上限时下次重试）
  var iconCache = {};
  var iconPending = {};
  var iconFailures = {};
  var ICON_MAX_TRIES = 3;
  // 无 UI 插件：先等插件输出，超时没等到才收起搜索框。
  var outputSeq = 0;
  var outputTimer = null;
  // Shift 预览：按住 Shift 显示当前选中项的预览，松手不关；
  // 预览已打开时再按一次 Shift 则关闭它（本次按住期间不再重开）。
  var shiftHeld = false;
  var previewKey = null;
  // 预览窗口当前是否处于打开状态
  var previewOpen = false;
  // 本次按住 Shift 已经用来关闭预览了：松手前不要再打开
  var previewSuppressed = false;
  // Shift 也可能只是组合键的修饰键（Shift+A 输入大写、Shift+方向键选词）：
  // 按下后先等一小会儿，确认没有别的键参与再弹预览。
  var previewTimer = null;
  var PREVIEW_HOLD_DELAY_MS = 180;
  // 输入法活跃期：组合中，或距最近一次输入不超过 IME_GUARD_MS 时，Shift 只当输入法
  // 切换用（微软拼音/五笔就是轻点 Shift 切中英文），既不弹预览也不关预览。
  var imeComposing = false;
  var imeLastInputAt = 0;
  var IME_GUARD_MS = 700;
  // 搜索框命令执行中：Esc 优先取消命令而不是清空输入
  var commandRunning = false;
  var commandCancelled = false;

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error('Tauri IPC 未就绪'));
    }
    return I.invoke(cmd, payload || {});
  }

  // Rust 侧 emit 的 payload 可能是字符串，需要兜底解析
  function parsePayload(p) {
    if (typeof p !== 'string') return p;
    try { return JSON.parse(p); } catch (e) { return p; }
  }

  function listen(name, handler) {
    var cb = I.transformCallback(function (ev) {
      handler(parsePayload(ev && ev.payload));
    }, false);
    // target 必须给：Tauri 2 的 EventTarget 是 `{kind:"Any"}` 结构，漏了订阅直接失败
    // （报错只在 webview 控制台，宿主日志里看不到 → 表现为"事件永远收不到"）
    return invoke('plugin:event|listen', {
      event: name,
      target: { kind: 'Any' },
      handler: cb
    });
  }

  // ---------- Shift 预览 ----------
  // 输入法活跃期：组合进行中，或刚打完字。此时 Shift 是输入法切换键，不能当预览开关。
  function imeActive() {
    return imeComposing || Date.now() - imeLastInputAt < IME_GUARD_MS;
  }
  function markImeInput() {
    imeLastInputAt = Date.now();
  }

  // 预览已经开着时，跟着选中项换内容；没开就不主动弹（弹由 Shift 按下负责）。
  function syncPreview() {
    if (!shiftHeld || previewSuppressed || !previewOpen) return;
    var hit = hits[active];
    if (!hit) {
      previewKey = null;
      previewOpen = false;
      invoke('preview_hide').catch(function () {});
      return;
    }
    if (hit.id === previewKey) return;
    previewKey = hit.id;
    invoke('preview_show', { hit: hit })
      .then(function (ok) {
        // 不支持预览（插件动作 / 命令 / 复制项…）：宿主已经收起窗口，
        // 这里同步状态并明确提示，避免看起来像"按 Shift 没反应"。
        if (!ok) {
          if (previewKey === hit.id) previewKey = null;
          previewOpen = false;
          toast(T('main.status.previewUnsupported', '该结果不支持预览'));
        }
      })
      .catch(function () {
        if (previewKey === hit.id) previewKey = null;
      });
  }

  // Shift 按下（本地认为预览没开）：让宿主按真实状态决定开还是关。
  // 前端这份 previewOpen 只是缓存，漏事件时会和宿主脱节，开关判定不能交给它。
  // releaseAfter：轻点 Shift（keyup 前没按住到延迟）时，等开关落地后再上报松开，
  // 否则 preview_release 可能先于 show 到达宿主，按住态会被 show 再置回 true。
  function togglePreview(releaseAfter) {
    var hit = hits[active];
    if (!hit) {
      if (releaseAfter) invoke('preview_release').catch(function () {});
      return;
    }
    previewKey = hit.id;
    invoke('preview_toggle', { hit: hit })
      .then(function (state) {
        if (state === 'shown') {
          // 弹出期间用户又按了别的键（Shift 组合）或关掉了：把窗口收回去
          if (previewSuppressed) {
            previewOpen = false;
            if (previewKey === hit.id) previewKey = null;
            invoke('preview_hide').catch(function () {});
            return;
          }
          previewOpen = true;
          return;
        }
        previewOpen = false;
        if (previewKey === hit.id) previewKey = null;
        if (state === 'unsupported') {
          toast(T('main.status.previewUnsupported', '该结果不支持预览'));
        }
      })
      .catch(function () {
        previewOpen = false;
        if (previewKey === hit.id) previewKey = null;
      })
      .then(function () {
        if (releaseAfter) invoke('preview_release').catch(function () {});
      });
  }

  function stopPreview() {
    // 松手不关窗：预览留在屏幕上，由预览窗口自己的"关闭"按钮收起。
    // 但要告诉宿主松开 Shift 了，否则主窗口的失焦隐藏会一直被豁免。
    if (!shiftHeld) return;
    shiftHeld = false;
    // 按住还没到延迟就松手：轻点 Shift 也是一次开关（绝大多数人就是这么按的）。
    // 组合键（Shift+A 大写、Shift+方向键）在 keydown 时已经把计时器清掉并置了
    // previewSuppressed，这里 pending/suppressed 都不成立，不会误弹。
    var pending = previewTimer;
    var suppressed = previewSuppressed;
    clearTimeout(previewTimer);
    previewTimer = null;
    previewSuppressed = false;
    if (pending && !suppressed) {
      togglePreview(true);
      return;
    }
    invoke('preview_release').catch(function () {});
  }

  var toastTimer = null;
  function toast(text, isError) {
    toastEl.textContent = text;
    toastEl.hidden = false;
    toastEl.className = 'toast' + (isError ? ' error' : '');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { toastEl.hidden = true; }, 2600);
  }

  // ---------- 渲染 ----------
  function sourceLabel(hit) {
    if (hit.source === 'start_menu') return T('main.source.start_menu', '开始菜单');
    if (hit.source === 'desktop') return T('main.source.desktop', '桌面');
    if (hit.source === 'custom') return T('main.source.custom', '自定义目录');
    if (hit.source === 'registry') return T('main.source.registry', '已安装');
    if (hit.source === 'dir_scan') return T('main.source.dir_scan', '程序目录');
    if (hit.source === 'manual') return T('main.source.manual', '系统工具');
    if (hit.source === 'action') return T('main.source.action', '指令');
    if (hit.source === 'winop') return T('main.source.winop', '窗口操作');
    if (hit.source === 'calc') return T('main.source.calc', '计算 · 单击复制');
    if (hit.source === 'clock') return T('main.source.clock', '系统时间 · 单击复制');
    if (hit.source === 'everything') return T('main.source.everything', 'Everything · 双击打开');
    if (hit.source === 'bookmark:chrome') return T('main.source.bookmark.chrome', 'Chrome 收藏夹');
    if (hit.source === 'bookmark:edge') return T('main.source.bookmark.edge', 'Edge 收藏夹');
    if (hit.source === 'time') return T('main.source.time', '时间戳 · 单击复制');
    if (hit.source === 'command') return T('main.source.command', '命令 · Enter 执行');
    if (hit.source === 'command:out') return T('main.source.command.out', '输出 · 单击复制');
    if (hit.source === 'command:err') return T('main.source.command.err', '错误 · 单击复制');
    if (hit.source === 'snippet') return T('main.source.snippet', '片段 · Enter 粘贴');
    if (hit.source === 'websearch') return T('main.source.websearch', '网页搜索 · Enter 打开');
    if (hit.source === 'system') return T('main.source.system', '系统命令 · Enter 执行');
    if (hit.source === 'window') return T('main.source.window', '已开窗口 · Enter 切换');
    if (hit.kind === 'output') return T('main.source.output', '插件输出 · 单击复制');
    if (hit.source === 'url') return T('main.source.url', 'URL');
    if (hit.source === 'path') return T('main.source.path', '路径');
    if (hit.source === 'uri') return T('main.source.uri', '系统');
    if (hit.source && hit.source.indexOf('plugin:') === 0) return T('main.source.plugin', '插件');
    return hit.source || '';
  }

  function highlight(title, query) {
    var idx = title.toLowerCase().indexOf(query.toLowerCase().trim());
    if (idx < 0 || !query.trim()) return escapeHtml(title);
    return (
      escapeHtml(title.slice(0, idx)) +
      '<mark>' + escapeHtml(title.slice(idx, idx + query.trim().length)) + '</mark>' +
      escapeHtml(title.slice(idx + query.trim().length))
    );
  }

  function escapeHtml(s) {
    return String(s)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function avatarText(title) {
    var t = (title || '?').trim();
    // 中文名取首字，英文名取首字母大写
    var c = t.charAt(0);
    return /[a-z]/.test(c) ? c.toUpperCase() : c;
  }

  // 只有三个常用工具带内联图标；其他 action / 应用仍用系统图标或首字。
  function toolIcon(hit) {
    var p = hit.payload;
    if (hit.kind !== 'action' || !p || p.type !== 'action') return null;
    return TOOL_ICONS[p.name] || null;
  }

  function avatarHtml(hit) {
    var svg = toolIcon(hit);
    if (svg) return '<span class="avatar tool">' + svg + '</span>';
    return '<span class="avatar">' + escapeHtml(avatarText(hit.title)) + '</span>';
  }

  // 把列表里所有指向同一路径的头像换成系统图标
  function paintIcon(path, url) {
    if (!url) return;
    var rows = list.querySelectorAll('[data-icon]');
    for (var i = 0; i < rows.length; i++) {
      if (rows[i].dataset.icon !== path) continue;
      var avatar = rows[i].querySelector('.avatar');
      if (!avatar || avatar.classList.contains('tool')) continue;
      avatar.textContent = '';
      var img = document.createElement('img');
      img.src = url;
      img.alt = '';
      avatar.appendChild(img);
    }
  }

  function ensureIcon(path) {
    if (!path) return;
    if (Object.prototype.hasOwnProperty.call(iconCache, path)) {
      if (iconCache[path]) { paintIcon(path, iconCache[path]); return; }
      // 失败未到上限：丢掉 null 记录再问一次，避免一次失败永久停在首字头像
      if ((iconFailures[path] || 0) >= ICON_MAX_TRIES) return;
      delete iconCache[path];
    }
    if (iconPending[path]) return;
    iconPending[path] = true;
    invoke('icon_for', { path: path })
      .then(function (url) {
        iconCache[path] = url || null;
        if (url) delete iconFailures[path];
        else iconFailures[path] = (iconFailures[path] || 0) + 1;
        delete iconPending[path];
        paintIcon(path, iconCache[path]);
      })
      .catch(function () {
        iconCache[path] = null;
        iconFailures[path] = (iconFailures[path] || 0) + 1;
        delete iconPending[path];
      });
  }

  // 默认面板（空查询）：每组一排横向卡片，第一排最近使用，第二排常用工具。
  function renderPanel() {
    var order = [];
    var byGroup = {};
    hits.forEach(function (hit, i) {
      var g = hit.group || '';
      if (!byGroup[g]) { byGroup[g] = []; order.push(g); }
      byGroup[g].push({ hit: hit, index: i });
    });
    order.forEach(function (g) {
      var sec = document.createElement('li');
      sec.className = 'panel-section';
      var title = document.createElement('div');
      title.className = 'section-title';
      var label = document.createElement('span');
      label.textContent = groupLabel(g);
      title.appendChild(label);
      // 最近使用是历史数据，给一个就地清空的入口。
      if (g === 'recent') {
        var clearBtn = document.createElement('button');
        clearBtn.type = 'button';
        clearBtn.className = 'section-clear';
        clearBtn.textContent = T('main.recent.clear', '清除');
        clearBtn.title = T('main.recent.clearTitle', '清空最近使用');
        clearBtn.addEventListener('click', clearRecent);
        title.appendChild(clearBtn);
      }
      sec.appendChild(title);
      var tiles = document.createElement('div');
      tiles.className = 'tiles';
      // 常用工具的序号就是 Alt+数字 的编号（1 起），只算本组
      var toolNo = 0;
      byGroup[g].forEach(function (entry) {
        if (g === 'tools') toolNo++;
        tiles.appendChild(makeTile(entry.hit, entry.index, g === 'tools' ? toolNo : 0));
      });
      sec.appendChild(tiles);
      list.appendChild(sec);
    });
  }

  // 清空"最近使用"，再重走一次搜索把默认面板刷成最新状态。
  function clearRecent(e) {
    if (e) e.stopPropagation();
    status.textContent = T('main.recent.clearing', '清除中…');
    invoke('clear_recent')
      .then(function () {
        toast(T('main.recent.cleared', '已清空最近使用'));
        refreshSearch();
      })
      .catch(function (err) {
        status.textContent = T('main.recent.clearFailed', '清除失败');
        toast(T('main.recent.clearFailedDetail', '清除失败：') + err, true);
      });
  }

  // ---------- 常用工具 ----------
  // settings.tools 的当前值（原始条目：内置 id / app:... / plugin:...）
  var pinnedTools = [];

  function loadPinnedTools() {
    invoke('get_settings')
      .then(function (s) { pinnedTools = (s && s.tools) || []; })
      .catch(function () {});
  }

  // 搜索结果里哪些行能加进常用工具：应用与插件。
  // 插件行的 id 是 plugin://name#slug，必须用 payload 里的 plugin_id。
  function toolValue(hit) {
    if (hit.group === 'tools') return null;
    if (hit.kind === 'plugin' && hit.payload && hit.payload.plugin_id) {
      return 'plugin:' + hit.payload.plugin_id;
    }
    if (hit.kind === 'app') return 'app:' + hit.id;
    return null;
  }

  function setAddState(btn, added) {
    btn.textContent = added ? T('main.tile.added', '已加入') : T('main.tile.addLabel', '加入常用工具');
    btn.disabled = added;
  }

  // 追加到末尾：顺序即卡片顺序与 Alt+数字
  function addTool(value, btn) {
    if (pinnedTools.indexOf(value) >= 0) return;
    invoke('get_settings')
      .then(function (s) {
        var tools = (s && s.tools) || [];
        if (tools.indexOf(value) >= 0) {
          pinnedTools = tools;
          if (btn) setAddState(btn, true);
          return null;
        }
        if (tools.length >= 9) {
          toast(T('main.tile.max', '常用工具最多 9 个'), true);
          return null;
        }
        var next = tools.concat([value]);
        return invoke('set_settings', { patch: { tools: next } }).then(function () {
          pinnedTools = next;
          if (btn) setAddState(btn, true);
          toast(T('main.tile.addedToast', '已加入常用工具'));
        });
      })
      .catch(function (e) { toast(T('main.tile.addFailed', '添加失败：') + e, true); });
  }

  function removeTool(value) {
    invoke('get_settings')
      .then(function (s) {
        var tools = (s && s.tools) || [];
        var next = tools.filter(function (v) { return v !== value; });
        if (next.length === tools.length) return null;
        return invoke('set_settings', { patch: { tools: next } }).then(function () {
          pinnedTools = next;
          toast(T('main.tile.removedToast', '已从常用工具移除'));
          refreshSearch();
        });
      })
      .catch(function (e) { toast(T('main.tile.removeFailed', '移除失败：') + e, true); });
  }

  function makeTile(hit, i, toolNo) {
    var rowGen = gate.gen();
    var isTool = hit.group === 'tools';
    var btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'tile' + (i === active ? ' active' : '');
    btn.dataset.index = String(i);
    btn.dataset.kind = hit.kind;
    if (hit.icon) btn.dataset.icon = hit.icon;
    var svg = toolIcon(hit);
    if (svg) btn.dataset.tool = hit.payload.name;
    btn.innerHTML = avatarHtml(hit) +
      '<span class="tile-title">' + escapeHtml(hit.title) + '</span>';
    // 常用工具单击即执行；最近使用单击只选中，双击才执行（与列表态一致）。
    btn.title = isTool
      ? (toolNo ? TF('main.tile.runWithKey', { n: toolNo }, '单击执行（Alt+' + toolNo + '）') : T('main.tile.run', '单击执行'))
      : T('main.tile.dblclick', '双击执行（Enter 也可）');
    if (isTool && toolNo && toolNo <= 9) {
      var key = document.createElement('span');
      key.className = 'tile-key';
      key.textContent = String(toolNo);
      btn.appendChild(key);
    }
    if (isTool && hit.pin) {
      // 记录 pin 值：拖动排序结束后按 DOM 顺序读回来写回 settings.tools
      btn.dataset.pin = hit.pin;
      attachToolDrag(btn);
      var rm = document.createElement('span');
      rm.className = 'tile-remove';
      rm.setAttribute('role', 'button');
      rm.title = T('main.tile.remove', '从常用工具移除');
      rm.textContent = '×';
      rm.addEventListener('click', function (e) {
        e.stopPropagation();
        e.preventDefault();
        removeTool(hit.pin);
      });
      rm.addEventListener('dblclick', function (e) { e.stopPropagation(); });
      btn.appendChild(rm);
    }
    btn.addEventListener('click', function () {
      // 拖动刚结束时浏览器仍会补一个 click：别把工具跑起来
      if (suppressTileClick) return;
      active = i;
      updateActive();
      if (isTool) run(i, rowGen);
    });
    btn.addEventListener('dblclick', function () {
      if (!isTool) run(i, rowGen);
    });
    btn.addEventListener('mousemove', function () {
      if (active !== i) { active = i; updateActive(); }
    });
    return btn;
  }

  // ---------- 常用工具拖动排序（默认面板内直接拖） ----------
  // 拖动刚结束时浏览器会补一个 click，用它挡掉"松手就把工具跑起来"。
  var suppressTileClick = false;
  // 拖动阈值（px）：小于它当点击，避免轻微抖动被当成拖动。
  var TOOL_DRAG_THRESHOLD = 6;

  /// 给一个常用工具卡片挂上拖动排序。
  /// 用 pointer 事件而非 HTML5 dnd：WKWebView 里 dragover 不稳。
  function attachToolDrag(tile) {
    tile.addEventListener('pointerdown', function (down) {
      if (down.button !== 0) return;
      var grid = tile.parentNode;
      if (!grid || grid.classList.contains('tiles') === false) return;
      // 点右上角 × 时不该进入拖动
      if (down.target && down.target.classList && down.target.classList.contains('tile-remove')) return;

      var startX = down.clientX;
      var startY = down.clientY;
      var dragging = false;
      var prevX = startX;

      function onMove(e) {
        var dx = e.clientX - startX;
        var dy = e.clientY - startY;
        if (!dragging) {
          if (Math.abs(dx) < TOOL_DRAG_THRESHOLD && Math.abs(dy) < TOOL_DRAG_THRESHOLD) return;
          dragging = true;
          tile.classList.add('dragging');
          document.body.classList.add('tool-dragging');
          tile.setPointerCapture(e.pointerId);
        }
        e.preventDefault();
        var goingRight = e.clientX > prevX;
        prevX = e.clientX;
        // 卡片是横向流式排列：按"中点"判断是否越过邻居
        var items = Array.prototype.slice.call(grid.querySelectorAll('.tile'));
        for (var i = 0; i < items.length; i++) {
          var other = items[i];
          if (other === tile) continue;
          var r = other.getBoundingClientRect();
          var midX = r.left + r.width / 2;
          var midY = r.top + r.height / 2;
          var sameRow = Math.abs(e.clientY - midY) < r.height / 2;
          if (!sameRow) {
            // 跨行：按行中线决定插到该行前还是后
            if (dy > 0 && e.clientY > midY &&
                tile.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING) {
              grid.insertBefore(tile, other.nextSibling);
              return;
            }
            if (dy < 0 && e.clientY < midY &&
                tile.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_PRECEDING) {
              grid.insertBefore(tile, other);
              return;
            }
            continue;
          }
          if (goingRight && e.clientX > midX &&
              tile.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING) {
            grid.insertBefore(tile, other.nextSibling);
            return;
          }
          if (!goingRight && e.clientX < midX &&
              tile.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_PRECEDING) {
            grid.insertBefore(tile, other);
            return;
          }
        }
      }

      function onUp() {
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', onUp);
        window.removeEventListener('pointercancel', onUp);
        document.body.classList.remove('tool-dragging');
        if (!dragging) return;
        tile.classList.remove('dragging');
        // 挡掉紧随其后的 click（否则松手会执行工具）
        suppressTileClick = true;
        setTimeout(function () { suppressTileClick = false; }, 0);
        var grid2 = tile.parentNode;
        if (!grid2) return;
        var order = Array.prototype.slice
          .call(grid2.querySelectorAll('.tile'))
          .map(function (el) { return el.dataset.pin; })
          .filter(Boolean);
        if (!order.length) return;
        invoke('set_settings', { patch: { tools: order } })
          .then(function () {
            pinnedTools = order;
            toast(T('main.tile.reordered', '顺序已保存'));
            refreshSearch();
          })
          .catch(function (e) { toast(T('main.tile.reorderFailed', '保存顺序失败：') + e, true); refreshSearch(); });
      }

      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', onUp);
      window.addEventListener('pointercancel', onUp);
    });
  }

  // ---------- 文件动作菜单 ----------
  function isFileHit(hit) {
    return !!hit && hit.kind === 'file' && hit.payload && hit.payload.type === 'open' && hit.payload.path;
  }

  var fileMenuEl = null;

  function closeFileMenu() {
    if (fileMenuEl) {
      fileMenuEl.remove();
      fileMenuEl = null;
    }
  }

  function fileAction(path, action) {
    closeFileMenu();
    if (action === 'transfer_copy' || action === 'transfer_move') {
      invoke('file_transfer', { paths: [path], moveit: action === 'transfer_move' })
        .then(function (msg) { toast(msg); refreshSearch(); })
        .catch(function (e) {
          if (String(e).indexOf('取消') < 0) toast(String(e), true);
        });
      return;
    }
    invoke('file_action', { path: path, action: action })
      .then(function (msg) {
        if (msg) toast(msg);
        if (action === 'delete') refreshSearch();
      })
      .catch(function (e) { toast(String(e), true); });
  }

  var FILE_ACTIONS = [
    ['open', 'main.file.open', '打开'],
    ['open_with', 'main.file.openWith', '打开方式…'],
    ['reveal', 'main.file.reveal', '在资源管理器中定位'],
    ['copy_path', 'main.file.copyPath', '复制路径'],
    ['copy_file', 'main.file.copyFile', '复制文件'],
    ['add_buffer', 'main.file.addBuffer', '加入文件缓冲'],
    ['transfer_copy', 'main.file.copyTo', '复制到…'],
    ['transfer_move', 'main.file.moveTo', '移动到…'],
    ['delete', 'main.file.delete', '删除到回收站']
  ];

  // 统一动作表：宿主返回的 ID 是命名空间形式（file.open 等），旧的 file_action 命令
  // 用短名（open / add_buffer ...）。这里建立映射，让同一文件的动作 ID 在搜索与
  // 文件缓冲里一致（spec 验收 1），同时不改既有命令契约。
  // 菜单项以内置顺序为主（保留既有顺序习惯），追加宿主返回的插件动作。
  function fileMenuItems(mine) {
    var byId = {};
    (mine || []).forEach(function (a) { byId[a.id] = a; });
    var items = [];
    FILE_ACTIONS.forEach(function (entry) {
      var id = 'file.' + entry[0];
      if (byId[id]) items.push({ id: id, short: entry[0], key: entry[1], title: entry[2], plugin: null });
    });
    (mine || []).forEach(function (a) {
      if (a.source && a.source.kind === 'plugin') {
        var label = String(a.title || a.id);
        if (!a.title_key) label = a.id;
        items.push({ id: a.id, short: null, key: a.title_key, title: label, plugin: a.source.plugin });
      }
    });
    return items;
  }

  function openFileMenu(hit, anchor) {
    closeFileMenu();
    var path = hit.payload.path;
    var menu = document.createElement('div');
    menu.className = 'file-menu';
    var render = function (mine) {
      fileMenuItems(mine).forEach(function (item) {
        var btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'file-menu-item' + (item.short === 'delete' ? ' danger' : '');
        btn.textContent = T(item.key, item.title);
        btn.addEventListener('click', function (e) {
          e.stopPropagation();
          if (item.short) {
            fileAction(path, item.short);
          } else {
            // 插件动作：执行前由宿主复查目标/插件/权限
            invoke('result_action_run', { action: item.id, target: 'file', payload: path })
              .then(function (msg) { if (msg) toast(msg); closeFileMenu(); })
              .catch(function (err) { toast(String(err), true); });
          }
        });
        menu.appendChild(btn);
      });
      placeMenu(menu, anchor);
      fileMenuEl = menu;
    };
    invoke('result_actions', { target: 'file' })
      .then(render)
      .catch(function () { render(FILE_ACTIONS.map(function (e) { return { id: 'file.' + e[0] }; })); });
  }

  function placeMenu(menu, anchor) {
    document.body.appendChild(menu);
    // 菜单右对齐「⋯」按钮，避免从行首盖住标题；下方放不下时翻到按钮上方。
    var rect = anchor ? anchor.getBoundingClientRect() : null;
    var left = rect ? rect.right - menu.offsetWidth : 8;
    var top = rect ? rect.bottom + 4 : 44;
    if (rect && top + menu.offsetHeight > window.innerHeight - 8) {
      top = rect.top - menu.offsetHeight - 4;
    }
    menu.style.left = Math.max(8, Math.min(left, window.innerWidth - menu.offsetWidth - 8)) + 'px';
    menu.style.top = Math.max(8, Math.min(top, window.innerHeight - menu.offsetHeight - 8)) + 'px';
  }

  // 窗口行的动作菜单（spec 2026-12-26-unified-actions）：Tab 展开，Esc 退一级并恢复原行。
  // 与文件菜单同一套：内置在前 + 插件动作追加；执行前由宿主复查（窗口关了会明确报失效）。
  var rowMenuEl = null;
  var rowMenuRestore = null; // {hits:[], active:n} —— Esc 时把列表恢复回展开前的样子

  function closeRowMenu(restore) {
    if (rowMenuEl) {
      rowMenuEl.remove();
      rowMenuEl = null;
    }
    if (restore && rowMenuRestore) {
      var snap = rowMenuRestore;
      rowMenuRestore = null;
      hits = snap.hits;
      active = snap.active;
      render('');
      updateActive();
    } else {
      rowMenuRestore = null;
    }
  }

  // `hit` 是原结果行（窗口行带 pid/hwnd）—— 点动作时按原行执行，不做字符串拼装。
  function openRowMenu(targetKind, hit, anchor) {
    closeRowMenu(false);
    rowMenuRestore = { hits: hits.slice(), active: active };
    var menu = document.createElement('div');
    menu.className = 'file-menu';
    invoke('result_actions', { target: targetKind })
      .then(function (list) {
        (list || []).forEach(function (a) {
          var btn = document.createElement('button');
          btn.type = 'button';
          btn.className = 'file-menu-item';
          btn.textContent = T(a.title_key || a.id, a.title || a.id);
          btn.addEventListener('click', function (e) {
            e.stopPropagation();
            if (a.source && a.source.kind === 'plugin') {
              invoke('result_action_run', {
                action: a.id,
                target: targetKind,
                payload: payloadOf(hit)
              })
                .then(function (msg) { if (msg) toast(msg); closeRowMenu(true); })
                .catch(function (err) { toast(String(err), true); });
            } else if (a.id === 'window.focus' || a.id === 'app.launch') {
              closeRowMenu(true);
              invoke('invoke_hit', { hit: hit })
                .then(function (res) { if (res && res.message) toast(res.message); })
                .catch(function (err) { toast(String(err), true); });
            } else if (a.id === 'app.reveal' || a.id === 'app.copy_path' ||
                       a.id === 'window.minimize') {
              // 其余内置行动作走宿主：`result_action_run` 对内置动作落到
              // `run_builtin_row_action`（之前这三项一律提示「该动作暂不可用」）
              invoke('result_action_run', {
                action: a.id,
                target: targetKind,
                payload: payloadOf(hit)
              })
                .then(function (msg) { if (msg) toast(msg); closeRowMenu(true); })
                .catch(function (err) { toast(String(err), true); });
            } else {
              closeRowMenu(true);
              toast(T('actions.notImplemented', '该动作暂不可用') + '：' + a.id, true);
            }
          });
          menu.appendChild(btn);
        });
        placeMenu(menu, anchor);
        rowMenuEl = menu;
      })
      .catch(function (err) { toast(String(err), true); });
    // 偏好三项（spec 2026-12-26-result-preferences）：只对按稳定 ID 可绑定的行给出
    // （应用 / 插件命令 / 动作 / 片段）；隐藏后可从 设置 → 常规 的结果偏好里恢复。
    if (hit && hit.id && (hit.kind === 'app' || hit.kind === 'plugin' ||
        hit.kind === 'action' || hit.kind === 'snippet')) {
      var prefItems = [
        ['alias', 'resultPref.alias', '把当前查询绑定为它的别名', 'result_pref_add_alias', { word: q.value, hit_id: hit.id }],
        ['pin', 'resultPref.pin', '固定为当前查询的首选', 'result_pref_add_pin', { query: q.value, hit_id: hit.id }],
        ['hide', 'resultPref.hide', '隐藏这个结果', 'result_pref_hide', { hit_id: hit.id }]
      ];
      prefItems.forEach(function (p) {
        var b = document.createElement('button');
        b.type = 'button';
        b.className = 'file-menu-item';
        b.textContent = T(p[1], p[2]);
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          invoke(p[3], p[4])
            .then(function () {
              toast(T('resultPref.saved', '已保存'));
              closeRowMenu(false);
              refreshSearch();
            })
            .catch(function (err) { toast(String(err), true); });
        });
        menu.appendChild(b);
      });
    }
    document.body.appendChild(menu);
  }

  // 给宿主复查目标用的字符串载荷（文件路径 / 窗口 pid / 选区文本）。
  function payloadOf(hit) {
    if (!hit || !hit.payload) return '';
    if (hit.payload.path) return String(hit.payload.path);
    // 应用行是 `{type:'launch', target:{path}}`：定位 / 复制路径要用它
    if (hit.payload.target && hit.payload.target.path) return String(hit.payload.target.path);
    if (hit.payload.pid !== undefined) return String(hit.payload.pid);
    return '';
  }

  // ---------- 「下一步」菜单（spec 2026-12-27-pipeline-next-menu） ----------
  // 插件在结果里显式提交内容（efto.pipeline.offer）后，该插件的输出行上按 Tab 打开「下一步」：
  // 列出兼容且启用的接收方及来源，↑↓ 选择、Enter 或点击确认、Esc 取消并恢复来源结果。
  // 状态由宿主事件 pipeline:changed 刷新，offer ID 绑定到来源插件，不用全局最新值顶替。
  var pipelineState = null; // 最近一次宿主状态（不含正文与路径）
  var nextMenuEl = null;
  var nextMenu = null; // { offer_id, receivers, index }
  var nextMenuRestore = null;
  var nextSeq = 0;

  function outputPluginId(hit) {
    if (!hit || hit.kind !== 'output') return '';
    var src = String(hit.source || '');
    if (src.indexOf('plugin:') !== 0) return '';
    return src.slice('plugin:'.length);
  }

  function refreshPipelineState() {
    invoke('pipeline_state')
      .then(function (st) { pipelineState = st || null; })
      .catch(function () {});
  }

  function closeNextMenu(restore) {
    nextSeq++;
    if (nextMenuEl) { nextMenuEl.remove(); nextMenuEl = null; }
    nextMenu = null;
    if (restore && nextMenuRestore) {
      var snap = nextMenuRestore;
      nextMenuRestore = null;
      hits = snap.hits;
      active = snap.active;
      render('');
      updateActive();
    } else {
      nextMenuRestore = null;
    }
  }

  function cancelNextOffer(offerId) {
    if (!offerId) return;
    invoke('pipeline_cancel', { offer_id: offerId }).catch(function () {});
  }

  function markNextActive() {
    if (!nextMenuEl || !nextMenu) return;
    var items = nextMenuEl.querySelectorAll('.file-menu-item');
    // 第 0 项是来源说明
    for (var i = 1; i < items.length; i++) {
      var on = (i - 1) === nextMenu.index;
      items[i].style.background = on ? 'var(--accent-soft)' : '';
      items[i].style.color = on ? 'var(--accent)' : '';
    }
  }

  function renderNextMenu(anchor, payload) {
    // 只替换菜单本体：nextMenuRestore（展开前的列表快照）要留到 Esc 恢复用
    if (nextMenuEl) { nextMenuEl.remove(); nextMenuEl = null; }
    nextMenu = null;
    var offer = payload && payload.offer;
    var reason = (payload && payload.reason) || 'no_content';
    var menu = document.createElement('div');
    menu.className = 'file-menu';
    var head = document.createElement('button');
    head.type = 'button';
    head.className = 'file-menu-item';
    head.disabled = true;
    var headText;
    if (reason === 'ok' && offer) {
      headText = T('main.next.title', '下一步') + ' · ' +
        (offer.from_name || offer.from || '') + (offer.label ? ' · ' + offer.label : '');
    } else if (reason === 'no_receivers') {
      headText = T('main.next.noReceivers', '没有已启用且接受该类型的插件');
    } else if (reason === 'other_source') {
      headText = T('main.next.otherSource', '当前内容来自其他插件，这个结果不能继续');
    } else {
      headText = T('main.next.noContent', '这个结果没有可继续提交的内容');
    }
    head.textContent = headText;
    menu.appendChild(head);
    var recvs = (reason === 'ok' && offer && offer.receivers) ? offer.receivers : [];
    nextMenu = recvs.length ? { offer_id: offer.offer_id, receivers: recvs, index: 0 } : (offer ? { offer_id: offer.offer_id, receivers: [], index: 0 } : null);
    recvs.forEach(function (r, i) {
      var btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'file-menu-item';
      btn.textContent = (r.name || r.plugin) + (r.name && r.name !== r.plugin ? ' (' + r.plugin + ')' : '');
      btn.addEventListener('click', function (e) {
        e.stopPropagation();
        confirmNext(i);
      });
      menu.appendChild(btn);
    });
    placeMenu(menu, anchor);
    nextMenuEl = menu;
    markNextActive();
  }

  function confirmNext(index) {
    if (!nextMenu) return;
    if (index !== undefined) nextMenu.index = index;
    var cur = nextMenu;
    var recv = cur.receivers[cur.index];
    if (!recv) return;
    var offerId = cur.offer_id;
    closeNextMenu(true);
    invoke('pipeline_bind', { offer_id: offerId, receiver: recv.plugin })
      .then(function (res) {
        var msg = res && res.message ? res.message : '';
        if (msg) toast(msg);
        // 不立刻收起主窗口：接收方可能把结果推回列表，或打开自己的 UI 窗口。
        status.textContent = msg || T('main.status.ready', '就绪');
      })
      .catch(function (e) {
        toast(String(e), true);
        status.textContent = T('main.status.runFailed', '执行失败');
      });
  }

  function openNextMenu(hit, anchor) {
    var plugin = outputPluginId(hit);
    if (!plugin) return;
    var seq = ++nextSeq;
    if (!nextMenuEl) nextMenuRestore = { hits: hits.slice(), active: active };
    invoke('pipeline_next', { plugin: plugin })
      .then(function (payload) {
        if (seq !== nextSeq || hits[active] !== hit) return;
        if (payload && payload.offer && (payload.offer.offer_id !== hit.offerId || payload.offer.from !== plugin)) {
          closeNextMenu(false);
          toast(T('main.next.replaced', '内容已更新，请重新打开下一步'), true);
          return;
        }
        if (!payload || payload.reason === 'no_content' || payload.reason === 'other_source') {
          toast(T('main.next.noContent', '这个结果没有可继续提交的内容'), true);
          closeNextMenu(true);
          return;
        }
        renderNextMenu(anchor, payload);
      })
      .catch(function (e) { if (seq === nextSeq) toast(String(e), true); });
  }

  document.addEventListener('mousedown', function (e) {
    if (fileMenuEl && !fileMenuEl.contains(e.target)) closeFileMenu();
    if (rowMenuEl && !rowMenuEl.contains(e.target)) closeRowMenu(false);
    // 点空白只收起菜单、不取消引用（引用 60 秒后自然过期，可再次按 Tab 打开）
    if (nextMenuEl && !nextMenuEl.contains(e.target)) closeNextMenu(false);
  });

  function render(query) {
    var rowGen = gate.gen();
    list.innerHTML = '';
    empty.hidden = hits.length > 0 || !!query.trim();
    // 默认面板的分组标题是"展示用"行：不写 data-index，不参与 active 索引
    var panelMode = isPanel();
    list.className = 'results' + (panelMode ? ' panel-mode' : '');
    if (panelMode) {
      renderPanel();
      // 必须在整块面板挂到 list 之后才补图标：paintIcon 依赖 DOM 查询，
      // 在 makeTile 里调会因节点还没入树而静默丢图（第二次渲染起必现）。
      hits.forEach(function (hit) { if (hit.icon) ensureIcon(hit.icon); });
      syncPreview();
      return;
    }
    var lastGroup = null;
    hits.forEach(function (hit, i) {
      if (hit.group && hit.group !== lastGroup) {
        var head = document.createElement('li');
        head.className = 'group-head';
        head.textContent = hit.group ? groupLabel(hit.group) : '';
        list.appendChild(head);
      }
      lastGroup = hit.group || null;
      var li = document.createElement('li');
      li.className = 'row' + (i === active ? ' active' : '');
      li.dataset.kind = hit.kind;
      li.dataset.source = hit.source || '';
      li.dataset.index = String(i);
      if (hit.icon) li.dataset.icon = hit.icon;
      var svg = toolIcon(hit);
      if (svg) li.dataset.tool = hit.payload.name;
      li.innerHTML =
        avatarHtml(hit) +
        '<span class="meta">' +
        '<span class="title">' + highlight(hit.title, query) + '</span>' +
        '<span class="subtitle">' + escapeHtml(hit.subtitle || '') + '</span>' +
        '</span>' +
        '<span class="badge">' + escapeHtml(sourceLabel(hit)) + '</span>';
      // - 应用 / 插件行右侧给一个"加入常用工具"小按钮，点它不会触发行本身的执行。
      var pinValue = toolValue(hit);
      if (pinValue) {
        var addBtn = document.createElement('button');
        addBtn.type = 'button';
        addBtn.className = 'row-add';
        addBtn.title = T('main.tile.add', '添加到常用工具');
        setAddState(addBtn, pinnedTools.indexOf(pinValue) >= 0);
        addBtn.addEventListener('click', function (e) {
          e.stopPropagation();
          addTool(pinValue, addBtn);
        });
        addBtn.addEventListener('dblclick', function (e) { e.stopPropagation(); });
        li.appendChild(addBtn);
      }
      // 文件行：右侧"⋯"打开动作菜单（Tab 同效），Ctrl+Enter 快速加入文件缓冲。
      if (isFileHit(hit)) {
        var fileBtn = document.createElement('button');
        fileBtn.type = 'button';
        fileBtn.className = 'row-file';
        fileBtn.textContent = '⋯';
        fileBtn.title = T('main.file.menu', '文件动作（Tab）');
        fileBtn.addEventListener('click', function (e) {
          e.stopPropagation();
          active = i;
          updateActive();
          openFileMenu(hit, fileBtn);
        });
        fileBtn.addEventListener('dblclick', function (e) { e.stopPropagation(); });
        li.appendChild(fileBtn);
      }
      // - copy_text 行（计算结果 / 时间戳 / 插件输出）：单击即"选中 + 执行"，因为复制就是动作；
      //   插件输出里 open 类的行不是 copy_text，仍然只选中、双击执行；
      // - 默认面板的常用工具行（group=tools）：单击即执行（用户明确要求"直接执行"）；
      // - 其他条目：单击只选中，双击才执行（避免手滑把程序开起来）；
      // - Enter 始终执行当前选中项，与鼠标行为无关。
      var isCopy = hit.payload && hit.payload.type === 'copy_text' &&
        (hit.kind === 'calc' || hit.kind === 'time' || hit.kind === 'output');
      var isTool = hit.group === 'tools' || windowOpsActive;
      li.addEventListener('click', function () {
        active = i;
        updateActive();
        if (isCopy || isTool) run(i, rowGen);
      });
      li.addEventListener('dblclick', function () {
        if (!isCopy && !isTool) run(i, rowGen);
      });
      var keyHint = (!panelMode && i < 9) ? i + 1 : 0;
      li.title = isCopy
        ? (keyHint
          ? TF('main.row.copyWithKey', { n: keyHint }, '单击复制（Alt+' + keyHint + '）')
          : T('main.row.copy', '单击复制'))
        : (isTool
          ? (keyHint
            ? TF('main.tile.runWithKey', { n: keyHint }, '单击执行（Alt+' + keyHint + '）')
            : T('main.tile.run', '单击执行'))
          : (keyHint
            ? TF('main.row.runWithKey', { n: keyHint }, '双击执行（Alt+' + keyHint + ' 或 Enter）')
            : T('main.tile.dblclick', '双击执行（Enter 也可）')));
      li.addEventListener('mousemove', function () {
        if (active !== i) { active = i; updateActive(); }
      });
      list.appendChild(li);
      if (hit.icon) ensureIcon(hit.icon);
    });
    syncPreview();
  }

  function updateActive() {
    var rows = list.querySelectorAll('[data-index]');
    for (var i = 0; i < rows.length; i++) {
      var idx = Number(rows[i].dataset.index);
      var base = rows[i].classList.contains('tile') ? 'tile' : 'row';
      rows[i].className = base + (idx === active ? ' active' : '');
    }
    var cur = list.querySelector('[data-index="' + active + '"]');
    if (cur && cur.scrollIntoView) {
      if (cur.offsetTop < list.scrollTop) {
        list.scrollTop = cur.offsetTop;
      } else if (cur.offsetTop + cur.offsetHeight > list.scrollTop + list.clientHeight) {
        list.scrollTop = cur.offsetTop + cur.offsetHeight - list.clientHeight;
      }
    }
    syncPreview();
  }

  // ---------- 搜索 ----------
  // 主查询成功且无结果时，才把输入本身当路径/URL 兜底打开（失败过的查询不兜底）。
  function fallbackOpen(text) {
    if (!text.trim() || !gate.canFallback()) return;
    invoke('invoke_hit', {
      hit: {
        kind: 'external', id: 'q:' + text, title: text, subtitle: '', score: 0,
        reason: '', icon: null, source: 'path',
        payload: { type: 'open', path: text }
      }
    }).catch(function (err) { toast(T('main.status.openFailed', '无法打开：') + err, true); });
  }

  function search(opts) {
    opts = opts || {};
    var text = q.value;
    var token = gate.token();
    var flow = gate.begin(text);
    if (flow.reused) return;
    busy = true;
    status.textContent = T('main.status.searching', '搜索中…');
    invoke('search', { query: text })
      .then(function (res) {
        var outcome = gate.succeed(token, text);
        if (!outcome.accepted || windowOpsActive) return;
        hits = res || [];
        active = 0;
        render(text);
        if (opts.noResultText && !hits.length) {
          status.textContent = T('main.status.noResult', '没有匹配项');
        } else {
          status.textContent = text.trim()
            ? TF('main.status.results', { n: hits.length }, hits.length + ' 条结果')
            : T('main.status.ready', '就绪');
        }
        if (opts.files !== false) scheduleFiles(text, token);
        if (inputPerfAt) {
          var inputMs = (window.performance && window.performance.now
            ? window.performance.now() : Date.now()) - inputPerfAt;
          inputPerfAt = 0;
          var raf = window.requestAnimationFrame || function (fn) { return setTimeout(fn, 16); };
          raf(function () { perfReport('input_to_frame', inputMs); });
        }
        if (opts.autoPlugin && hits.length === 1 && hits[0].kind === 'plugin') run(0);
        if (outcome.run) {
          if (hits.length) run(active);
          else fallbackOpen(text);
        }
      })
      .catch(function (e) {
        var outcome = gate.fail(token, text);
        if (!outcome.accepted || windowOpsActive) return;
        hits = [];
        render(text);
        status.textContent = T('main.status.searchFailed', '搜索失败');
        toast(T('main.status.searchFailedDetail', '搜索失败：') + e, true);
      })
      .then(function () {
        // 当前请求已落地，或它被作废且没有更新的在途查询：都结束忙碌态
        if (gate.isCurrent(token) || gate.inflightText() === null) busy = false;
      });
  }

  // 文件检索走独立异步命令：es 是子进程，不能卡在 UI 线程上；
  // 晚到的文件行只追加在应用结果后面（分数由后端压到应用条目之下）。
  function scheduleFiles(text, token) {
    var seq = ++fileSeq;
    clearTimeout(fileTimer);
    if (!text.trim()) return;
    // 命令前缀命中时后端已短路；这里再挡一层，省掉一次 es 调用
    if (hits.length && hits[0].kind === 'command') return;
    fileTimer = setTimeout(function () {
      invoke('search_files', { query: text })
        .then(function (res) {
          if (windowOpsActive) return;
          if (seq !== fileSeq || q.value !== text) return;
          if (!gate.acceptFile(token)) return;
          var merged = Gate.appendFileHits(hits, res || [], active);
          if (!merged.changed) return;
          hits = merged.hits;
          active = merged.active;
          render(text);
          if (!busy) status.textContent = TF('main.status.results', { n: hits.length }, hits.length + ' 条结果');
        })
        .catch(function () {});
    }, 180);
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(function () { timer = null; search(); }, 40);
  }

  // 主动刷新（清空最近使用、删除文件、重建索引等）：作废旧代次并立刻重查。
  function refreshSearch() {
    gate.bumpQuery();
    clearTimeout(timer);
    timer = null;
    search();
  }

  // ---------- 窗口操作二级菜单 ----------
  function isWindowTool(hit) {
    return !!hit && hit.kind === 'action' && hit.payload &&
      hit.payload.type === 'action' && hit.payload.name === 'tile_windows';
  }

  function winOp(name, titleKey, titleFb, subKey, subFb) {
    return {
      kind: 'action',
      id: 'winop:' + name,
      title: T(titleKey, titleFb),
      subtitle: T(subKey, subFb),
      score: 0,
      reason: '',
      icon: null,
      group: null,
      source: 'winop',
      payload: { type: 'action', name: name }
    };
  }

  // 「平铺窗口」不再直接执行，而是在结果列表里展开窗口操作。
  // 单项热键仍走后端直连，直接网格平铺。
  function openWindowOps() {
    gate.invalidateRequests();
    windowOpsActive = true;
    clearTimeout(timer);
    clearTimeout(fileTimer);
    fileSeq++;
    hits = [
      winOp('tile_windows', 'main.winop.grid', '平铺窗口',
        'main.winop.gridSub', '按网格铺满当前显示器'),
      winOp('window_min_others', 'main.winop.minOthers', '最小化其他窗口',
        'main.winop.minOthersSub', '保留搜索框下方的窗口，其余最小化'),
      winOp('window_min_all', 'main.winop.minAll', '最小化全部窗口',
        'main.winop.minAllSub', '所有可见窗口一起收起'),
      winOp('window_half_left', 'main.winop.halfLeft', '左半屏',
        'main.winop.halfLeftSub', '把搜索框下方的窗口放到左半屏'),
      winOp('window_half_right', 'main.winop.halfRight', '右半屏',
        'main.winop.halfRightSub', '把搜索框下方的窗口放到右半屏'),
      winOp('window_undo_tile', 'main.winop.undo', '还原上次平铺',
        'main.winop.undoSub', '恢复上一次平铺前的窗口位置')
    ];
    gate.adoptHits();
    active = 0;
    render('');
    status.textContent = T('main.winop.title', '窗口操作');
    syncPreview();
  }

  function searchInvocation(hit, query) {
    var p = hit.payload;
    var match = /^ai\s+([\s\S]+)$/i.exec(query.trim());
    if (!p || p.plugin_id !== 'ai-chat') return hit;
    // Recent items retain the original payload. Never replay a previous auto-send.
    if (p.cmd === 'ai-search') {
      return Object.assign({}, hit, { payload: Object.assign({}, p, { cmd: 'ai', feature: '' }) });
    }
    if (!match || p.cmd !== 'ai' || p.feature !== match[1]) return hit;
    return Object.assign({}, hit, { payload: Object.assign({}, p, { cmd: 'ai-search' }) });
  }

  function run(i, rowGen) {
    var gen = rowGen === undefined ? gate.hitsGen() : rowGen;
    if (gate.isStaleRow(gen)) return;
    var hit = hits[i];
    if (!hit) return;
    var fromMenu = windowOpsActive;
    if (fromMenu) windowOpsActive = false;
    if (!fromMenu && isWindowTool(hit)) {
      openWindowOps();
      return;
    }
    var isCommand = hit.kind === 'command' && hit.payload &&
      hit.payload.type === 'run_command' && hit.payload.command;
    if (isCommand) {
      commandRunning = true;
      commandCancelled = false;
    }
    var seqBefore = outputSeq;
    status.textContent = T('main.status.running', '执行中…');
    invoke('invoke_hit', { hit: searchInvocation(hit, q.value), query: q.value })
      .then(function (res) {
        var msg = res && typeof res === 'object' ? res.message : res;
        // 后端用这个固定字符串表示"命令已交给后台线程"，不是最终状态
        var running = msg === '执行中…';
        if (msg && !running) toast(msg);
        status.textContent = running
          ? T('main.status.running', '执行中…')
          : (msg || T('main.status.ready', '就绪'));
        // 命令只有内联模式会异步回传输出；终端模式/失败到这里就结束了
        if (isCommand && !running) commandRunning = false;
        // 无 UI 的后端插件：给输出留一个窗口期。输出到了就保留搜索框，
        // 没到（showNotification 这类）才收起。
        if (res && res.wait_output) {
          clearTimeout(outputTimer);
          if (outputSeq !== seqBefore) return;
          outputTimer = setTimeout(function () {
            if (outputSeq !== seqBefore) return;
            invoke('hide_main').catch(function () {});
          }, 700);
        }
      })
      .catch(function (e) {
        if (isCommand) {
          commandRunning = false;
          commandCancelled = false;
        }
        status.textContent = T('main.status.runFailed', '执行失败');
        toast(T('main.status.runFailedDetail', '执行失败：') + e, true);
        // 失败时保持窗口可见，方便看到原因
      });
  }

  function openSettings() {
    invoke('open_settings').catch(function (e) {
      toast(T('main.status.settingsFailed', '打开设置失败：') + e, true);
    });
  }

  // 插件把结果内联到输入框下方：替换当前列表，保持搜索框可见。
  function showPluginOutput(payload) {
    var items = (payload && payload.items) || [];
    clearTimeout(timer);
    timer = null;
    closeNextMenu(false);
    items.forEach(function (hit) {
      var echo = hit.payload && hit.payload.echo;
      hit.offerId = echo && Number.isSafeInteger(echo.offerId) ? echo.offerId : null;
    });
    gate.invalidateRequests();
    gate.adoptHits();
    hits = items;
    active = 0;
    fileSeq++; // 作废在途的文件检索，别把它混进插件输出
    clearTimeout(fileTimer);
    clearTimeout(outputTimer);
    render('');
    empty.hidden = items.length > 0;
    if (items[0] && items[0].offerId && items[0].payload.echo.openNext === true) {
      openNextMenu(items[0], list.querySelector('[data-index="0"]'));
    }
    status.textContent = items.length
      ? TF('main.plugin.outputCount', { plugin: payload.plugin || T('main.source.plugin', '插件'), n: items.length },
          (payload.plugin || '插件') + ' · ' + items.length + ' 条输出')
      : T('main.plugin.noOutput', '插件没有输出');
  }

  // 搜索框命令的结果：stdout / stderr 逐行变成可复制的行，错误行单独标红。
  function showCommandOutput(payload) {
    var p = payload || {};
    if (p.terminal) {
      status.textContent = T('main.command.terminal', '已在终端窗口中执行');
      return;
    }
    gate.invalidateRequests();
    gate.adoptHits();
    var items = [];
    function addLine(line, isError) {
      var text = String(line);
      if (!text.trim()) return;
      items.push({
        kind: 'output',
        id: 'command:' + (isError ? 'err' : 'out') + ':' + items.length,
        title: text,
        subtitle: isError ? T('main.source.command.err', '错误 · 单击复制') : T('main.source.command.out', '输出 · 单击复制'),
        score: 0,
        reason: '',
        icon: null,
        group: null,
        source: isError ? 'command:err' : 'command:out',
        payload: { type: 'copy_text', text: text, echo: { text: text } }
      });
    }
    if (p.ok === false && p.error) {
      addLine(p.error, true);
    } else {
      String(p.stdout || '').split(/\r?\n/).forEach(function (l) { addLine(l, false); });
      String(p.stderr || '').split(/\r?\n/).forEach(function (l) { addLine(l, true); });
    }
    hits = items;
    active = 0;
    fileSeq++; // 作废在途的文件检索
    clearTimeout(fileTimer);
    render('');
    empty.hidden = items.length > 0;
    var head = (p.shell ? p.shell + ' · ' : '') +
      (p.ok === false ? T('main.command.failed', '执行失败') : TF('main.command.exitCode', { code: p.code }, '退出码 ' + p.code));
    status.textContent = items.length
      ? head + ' · ' + TF('main.command.lineCount', { n: items.length }, items.length + ' 行')
      : head;
    if (p.truncated) toast(T('main.command.truncated', '输出过长，已截断'), true);
  }

  function reindex() {
    status.textContent = T('main.status.reindexing', '重建索引中…');
    invoke('refresh_index')
      .then(function (r) {
        toast(TF('main.status.reindexToast', { n: r.merged, ms: r.elapsed_ms },
          '索引已重建：' + r.merged + ' 条（' + r.elapsed_ms + 'ms）'));
        status.textContent = T('main.status.reindexed', '索引已更新');
        refreshSearch();
      })
      .catch(function (e) {
        status.textContent = T('main.status.reindexFailed', '重建失败');
        toast(T('main.status.reindexFailedDetail', '重建索引失败：') + e, true);
      });
  }

  // ---------- 键盘 ----------
  function isPanel() {
    return hits.some(function (hit) { return !!hit.group; });
  }

  // 默认面板按 group 分排；每排的索引顺序与 renderPanel 的渲染顺序一致。
  function panelRows() {
    var rows = [];
    var byGroup = {};
    hits.forEach(function (hit, i) {
      var g = hit.group || '';
      if (!byGroup[g]) { byGroup[g] = []; rows.push(byGroup[g]); }
      byGroup[g].push(i);
    });
    return rows;
  }

  // 左右在本排内移动（到边界停住），上下换排并尽量停在原来的列。
  function movePanel(dx, dy) {
    var rows = panelRows();
    if (!rows.length) return;
    var row = 0;
    var col = 0;
    for (var r = 0; r < rows.length; r++) {
      var c = rows[r].indexOf(active);
      if (c >= 0) { row = r; col = c; break; }
    }
    if (dy) {
      row = (row + dy + rows.length) % rows.length;
      col = Math.min(col, rows[row].length - 1);
    } else {
      col = Math.max(0, Math.min(rows[row].length - 1, col + dx));
    }
    active = rows[row][col];
    updateActive();
  }

  function scrollList(delta) {
    if (!hits.length) return;
    active = (active + delta + hits.length) % hits.length;
    updateActive();
  }

  // Alt+N 对应常用工具第 N 张卡片（1 起）；没有就返回 -1。
  function toolHitIndex(n) {
    var seen = 0;
    for (var i = 0; i < hits.length; i++) {
      if (hits[i].group !== 'tools') continue;
      seen++;
      if (seen === n) return i;
    }
    return -1;
  }

  document.addEventListener('keydown', function (e) {
    if (e.key === 'Shift') {
      if (e.repeat) return;
      // Shift 是开关：预览开着就关掉，没开就打开当前选中项
      // （不阻止默认行为，不影响大写输入）
      shiftHeld = true;
      clearTimeout(previewTimer);
      previewTimer = null;
      // 输入法活跃期（组合中 / 刚打完字）：Shift 是输入法切换键，静默跳过本次按下。
      // 不动预览窗口的既有状态，也不排按住计时器——本次按住期间到延迟也不弹。
      // isComposing / keyCode 229 覆盖不走 composition 事件的输入法路径。
      if (imeActive() || e.isComposing || e.keyCode === 229) {
        previewSuppressed = true;
        return;
      }
      if (previewOpen) {
        previewOpen = false;
        // 本次按住继续按住时（比如接着按方向键）不要再自动打开
        previewSuppressed = true;
        previewKey = null;
        invoke('preview_hide').catch(function () {});
        return;
      }
      // Shift 也常被当修饰键用（Shift+A 输入大写、Shift+方向键选词）：
      // 先等一小会儿，期间没有别的键按下才弹预览。
      previewSuppressed = false;
      previewTimer = setTimeout(function () {
        previewTimer = null;
        if (!shiftHeld || previewSuppressed) return;
        togglePreview();
      }, PREVIEW_HOLD_DELAY_MS);
      return;
    }
    if (shiftHeld) {
      // Shift 和其他键一起输入：本次按住期间不弹预览，已经弹出的也收掉
      // （输入法活跃期那次 Shift 已置 suppressed，这里保持静默，不重开）
      clearTimeout(previewTimer);
      previewTimer = null;
      previewSuppressed = true;
      if (previewOpen) {
        previewOpen = false;
        previewKey = null;
        invoke('preview_hide').catch(function () {});
      }
    }
    // 「下一步」菜单打开时接管键盘：↑↓ 选择、Enter 确认、Esc 取消并恢复来源结果。
    if (nextMenuEl) {
      if (e.key === 'ArrowDown' && nextMenu && nextMenu.receivers.length) {
        e.preventDefault();
        nextMenu.index = (nextMenu.index + 1) % nextMenu.receivers.length;
        markNextActive();
        return;
      }
      if (e.key === 'ArrowUp' && nextMenu && nextMenu.receivers.length) {
        e.preventDefault();
        nextMenu.index = (nextMenu.index - 1 + nextMenu.receivers.length) % nextMenu.receivers.length;
        markNextActive();
        return;
      }
      if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) {
        e.preventDefault();
        confirmNext();
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        var cancelId = nextMenu && nextMenu.offer_id;
        closeNextMenu(true);
        cancelNextOffer(cancelId);
        return;
      }
    }
    // 文件动作：Tab 打开菜单，Ctrl+Enter 快速加入文件缓冲。
    if (e.key === 'Tab') {
      var fileHit = hits[active];
      if (isFileHit(fileHit)) {
        e.preventDefault();
        openFileMenu(
          fileHit,
          list.querySelector('[data-index="' + active + '"] .row-file')
        );
        return;
      }
      // 窗口行：Tab 展开统一动作菜单（内置在前 + 插件动作）
      if (fileHit && fileHit.kind === 'window') {
        e.preventDefault();
        openRowMenu('window', fileHit, list.querySelector('[data-index="' + active + '"]'));
        return;
      }
      // 应用行：Tab 展开动作菜单（打开 / 定位 / 别名 / 固定 / 隐藏）
      if (fileHit && fileHit.kind === 'app') {
        e.preventDefault();
        openRowMenu('app', fileHit, list.querySelector('[data-index="' + active + '"]'));
        return;
      }
      // 插件输出行：该插件显式提交了内容时，Tab 打开「下一步」动作列表。
      // 只认「这个来源插件自己的」当前引用；没有可用内容时不拦截 —— 保留普通行原有的 Tab 行为。
      var rowPlugin = fileHit ? outputPluginId(fileHit) : '';
      if (rowPlugin && fileHit.offerId && pipelineState && pipelineState.from === rowPlugin) {
        e.preventDefault();
        openNextMenu(fileHit, list.querySelector('[data-index="' + active + '"]'));
        return;
      }
    }
    if (e.key === 'Enter' && e.ctrlKey) {
      var target = hits[active];
      if (isFileHit(target)) {
        e.preventDefault();
        fileAction(target.payload.path, 'add_buffer');
        return;
      }
    }
    if (e.key === 'Escape' && fileMenuEl) {
      e.preventDefault();
      closeFileMenu();
      return;
    }
    if (e.key === 'Escape' && rowMenuEl) {
      e.preventDefault();
      // 退一级并恢复展开菜单前的选中行（spec 验收 2）
      closeRowMenu(true);
      return;
    }
    if (e.altKey && /^[1-9]$/.test(e.key)) {
      // 默认面板：Alt+N 对应第 N 张常用工具卡片（保持原语义）；
      // 搜索结果：Alt+N 执行第 N 行，列表顺序就是 hits 顺序。
      var altIndex = isPanel() ? toolHitIndex(Number(e.key)) : Number(e.key) - 1;
      if (altIndex >= 0 && altIndex < hits.length) {
        e.preventDefault();
        run(altIndex);
        return;
      }
    }
    if (e.key === 'ArrowDown' || (e.ctrlKey && e.key === 'n')) {
      e.preventDefault();
      if (isPanel()) movePanel(0, 1); else scrollList(1);
    } else if (e.key === 'ArrowUp' || (e.ctrlKey && e.key === 'p')) {
      e.preventDefault();
      if (isPanel()) movePanel(0, -1); else scrollList(-1);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      // 列表态没有"行"的概念，不拦截，保留浏览器默认行为
      if (!isPanel()) return;
      e.preventDefault();
      movePanel(e.key === 'ArrowRight' ? 1 : -1, 0);
    } else if (e.key === 'Enter') {
      // 输入法组合中的 Enter 只确认组合，绝不执行。
      if (Gate.enterBlockedByIme(e, imeComposing)) return;
      e.preventDefault();
      // 跳过剩余防抖：立刻发出（或复用同代在途）查询，结果落地后执行一次。
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      if (gate.isFresh() && hits.length) {
        run(active);
        return;
      }
      if (!q.value.trim()) return;
      // 只有最新主查询成功且无结果时，才把输入本身当路径/URL 再试一次。
      if (gate.canFallback()) {
        fallbackOpen(q.value);
        return;
      }
      // 待发 / 在途 / 失败过：最多挂起一次执行，查询成功后再落地（失败则什么都不做）。
      if (!gate.pend(q.value)) return;
      search();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      // 命令执行中：Esc 的语义是取消命令，不是清空输入
      if (commandRunning) {
        commandCancelled = true;
        invoke('cancel_command').catch(function () {});
        status.textContent = T('main.status.cancelling', '正在取消…');
        setTimeout(function () {
          if (commandCancelled) {
            commandRunning = false;
            commandCancelled = false;
            status.textContent = T('main.status.cancelled', '已取消');
          }
        }, 1500);
        return;
      }
      if (windowOpsActive) { windowOpsActive = false; q.value = ''; gate.bumpQuery(); search(); return; }
      if (q.value) { q.value = ''; gate.bumpQuery(); schedule(); return; }
      // 隐藏窗口：作废在途请求与挂起执行，旧结果不能在下次显示时被误执行
      gate.invalidateRequests();
      clearTimeout(timer);
      timer = null;
      fileSeq++;
      clearTimeout(fileTimer);
      // 主动取消：宿主会在焦点仍属启动器时把焦点还给唤起前的窗口
      invoke('cancel_main').catch(function () {});
    } else if (e.altKey && (e.key === 'r' || e.key === 'R')) {
      e.preventDefault(); reindex();
    } else if (e.altKey && (e.key === 'p' || e.key === 'P')) {
      e.preventDefault(); openSettings();
    }
  });

  document.addEventListener('keyup', function (e) {
    // 组合过程中部分 keyup 的 key 会被改写成 "Process"，用 keyCode 兜住 Shift(16)，
    // 否则输入法活跃期按下的 Shift 没被识别成松开，按住态会残留。
    if (e.key === 'Shift' || e.keyCode === 16) stopPreview();
  });

  // 输入法组合边界：组合进行中 Shift 一定是输入法切换键。
  q.addEventListener('compositionstart', function () {
    imeComposing = true;
    markImeInput();
  });
  q.addEventListener('compositionend', function () {
    imeComposing = false;
    markImeInput();
  });
  // keydown 的 isComposing / keyCode 229 与 input 打点：覆盖不用 composition 事件的输入法路径。
  q.addEventListener('input', function (e) {
    // 组合过程中的 input 不算「上屏完成」，不打点（由 compositionend 负责）
    if (!e.isComposing) markImeInput();
    closeFileMenu();
    closeNextMenu(false);
    clearTimeout(outputTimer);
    windowOpsActive = false;
    // 输入一变，旧代次的在途请求、挂起执行与结果立即作废
    gate.bumpQuery();
    inputPerfAt = (window.performance && window.performance.now)
      ? window.performance.now() : Date.now();
    fileSeq++;
    clearTimeout(fileTimer);
    // 清空输入就回到默认面板（最近使用 + 常用工具）
    if (!q.value.trim()) { hits = []; active = 0; render(''); empty.hidden = false; status.textContent = T('main.status.ready', '就绪'); search(); return; }
    schedule();
  });

  document.getElementById('btn-settings').addEventListener('click', openSettings);

  // 窗口隐藏（失焦隐藏由宿主完成，没有额外事件）：作废在途请求与挂起执行，
  // 避免下次显示时把隐藏前的结果当成当前输入执行。
  document.addEventListener('visibilitychange', function () {
    if (!document.hidden) return;
    gate.invalidateRequests();
    clearTimeout(timer);
    timer = null;
    fileSeq++;
    clearTimeout(fileTimer);
  });

  // ---------- 与 Rust 的事件 ----------
  function focusInput() {
    q.focus();
    q.select();
  }

  if (I && I.transformCallback) {
    listen('main:show', function (showPayload) {
      if (showPayload && typeof showPayload.perf_session === 'string') {
        perfSession = showPayload.perf_session;
      }
      var wakeAt = (window.performance && window.performance.now)
        ? window.performance.now() : Date.now();
      // 主窗口重新出现（Esc/热键）时清掉预览状态，避免 Shift 卡在按下态
      gate.invalidateRequests();
      clearTimeout(timer);
      timer = null;
      fileSeq++;
      clearTimeout(fileTimer);
      closeFileMenu();
      closeNextMenu(false);
      refreshPipelineState();
      windowOpsActive = false;
      clearTimeout(previewTimer);
      previewTimer = null;
      shiftHeld = false;
      previewKey = null;
      previewOpen = false;
      previewSuppressed = false;
      imeComposing = false;
      imeLastInputAt = 0;
      focusInput();
      perfReport('wake_focus', ((window.performance && window.performance.now)
        ? window.performance.now() : Date.now()) - wakeAt);
      if (!q.value.trim()) { gate.bumpQuery(); search(); }
      else if (!gate.isFresh()) { gate.bumpQuery(); search(); }
    });
    // 划词翻译热键：宿主已经抓好了选中文本，这里只写入输入框并执行一次。
    // p.reason 非空表示宿主没能拿到选区：no_selection（没选中）或 no_permission
    // （macOS 未授予辅助功能）。两者提示不同、都不自动执行。
    listen('main:prefill', function (p) {
      var text = (p && typeof p.query === 'string') ? p.query : '';
      var reason = (p && typeof p.reason === 'string') ? p.reason : '';
      gate.bumpQuery();
      clearTimeout(timer);
      timer = null;
      fileSeq++;
      clearTimeout(fileTimer);
      windowOpsActive = false;
      closeFileMenu();
      shiftHeld = false;
      previewSuppressed = false;
      imeComposing = false;
      imeLastInputAt = 0;
      q.value = text;
      focusInput();
      if (reason === 'no_permission') {
        toast(T('main.toast.noPermission',
          '缺少辅助功能权限，无法读取选中文字：请在 设置 → 权限 中授权后重试'), true);
      } else if (reason === 'no_selection') {
        toast(T('main.toast.noSelection',
          '没有抓到选中的文本：先在其它窗口选中要翻译的内容'), true);
      }
      if (!text.trim()) { hits = []; active = 0; render(''); empty.hidden = false; return; }
      // 只在"抓到了文本且唯一命中是插件行"时自动执行：
      // 多结果时交给用户挑，免得误触发一次模型调用。
      search({ autoPlugin: !reason, noResultText: true, files: false });
    });
    listen('preview:closed', function () {
      // 预览被收起（预览页关闭按钮 / Shift 关闭）：只同步"窗口已关"。
      // 不改 shiftHeld、也不清按住计时器——按住状态只由 keydown/keyup 维护，
      // 这里改会让随后的 keyup 提前返回（宿主收不到 preview_release），
      // 也会把用户刚按下的那次 Shift 吞掉（第 3 次按 Shift 没反应就是这么来的）。
      previewKey = null;
      previewOpen = false;
    });
    // 宿主隐藏主窗口（失焦隐藏 / Esc 隐藏 / 执行成功收起）：作废旧请求与挂起执行
    listen('main:hide', function () {
      gate.invalidateRequests();
      clearTimeout(timer);
      timer = null;
      fileSeq++;
      clearTimeout(fileTimer);
      closeNextMenu(false);
    });
    listen('plugin:subtitle', function (text) {
      status.textContent = String(text || '');
    });
    listen('plugin:output', function (payload) {
      outputSeq++;
      showPluginOutput(payload);
    });
    // 跨插件传递状态变化（offer / bind / consumed / cancel / expire / drop / release）：
    // 载荷永不含正文与路径；只刷新状态，菜单开着时按 offer_id 关闭并给出原因。
    listen('pipeline:changed', function (p) {
      if (!p) return;
      pipelineState = p.state || null;
      if (!nextMenu) return;
      if (nextMenu.offer_id !== p.offer_id) {
        // 菜单对应的引用已被新 offer 顶掉：收起菜单，不让旧面板操作新引用
        if (p.event === 'offer') {
          closeNextMenu(true);
          toast(T('main.next.replaced', '内容已更新，请重新打开下一步'), true);
        }
        return;
      }
      var ev = String(p.event || '');
      if (ev !== 'expire' && ev !== 'cancel' && ev !== 'drop' && ev !== 'release') return;
      var reason = String(p.reason || '');
      closeNextMenu(true);
      if (ev === 'expire') toast(T('main.next.expired', '内容已过期，请重新提交'), true);
      else if (reason === 'permission_denied') toast(T('main.next.released', '接收方权限校验未通过，传递已取消'), true);
      else if (reason === 'startup_failed') toast(T('main.next.released', '接收方启动失败，传递已取消'), true);
      else if (reason === 'receiver_disabled') toast(T('main.next.released', '接收方不可用，传递已取消'), true);
      else toast(T('main.next.released', '内容传递已取消'), true);
    });
    refreshPipelineState();
    listen('command:result', function (payload) {
      var wasCancelled = commandCancelled;
      commandRunning = false;
      commandCancelled = false;
      if (wasCancelled && payload && payload.error) {
        status.textContent = T('main.status.cancelled', '已取消');
        return;
      }
      showCommandOutput(payload);
    });
    listen('plugin:error', function (p) {
      if (!p) return;
      if (p.timeout) {
        toast(TF('main.plugin.timeout', { plugin: p.plugin || '', message: p.message || '' },
          '插件 ' + (p.plugin || '') + ' 执行超时：' + (p.message || '')), true);
        return;
      }
      toast(TF('main.plugin.error', { plugin: p.plugin || '', message: p.message || '' },
        '插件 ' + (p.plugin || '') + ' 出错：' + (p.message || '')), true);
    });
    listen('main:toast', function (p) {
      toast(typeof p === 'string' ? p : (p && p.text) || '', p && p.error);
    });
    // 语言在设置窗口切换后由后端广播：整页重载，让 i18n 重新加载词典
    listen('settings:language', function () { location.reload(); });
  } else {
    status.textContent = T('main.toast.ipc', 'IPC 未就绪：请通过 tauri 构建运行');
  }

  // 首次进入展示"最近使用"面板；等词典就绪再渲染，避免动态文案停留在中文
  i18n.ready.then(function () {
    loadPinnedTools();
    search();
  });

})();
