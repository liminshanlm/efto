// markdown/ui.js —— 插件 UI（普通 webview，无 Node 权限）。
// 渲染在本地完成（render.js 是纯函数），文件读写只走宿主受限 API。

(function () {
  'use strict';

  var MD = (typeof MarkdownRender !== 'undefined' && MarkdownRender) || null;
  var HL = (typeof MarkdownHighlight !== 'undefined' && MarkdownHighlight) || null;
  var EOps = (typeof MarkdownEditorOps !== 'undefined' && MarkdownEditorOps) || null;
  var host = (typeof efto !== 'undefined' && efto) ? efto : null;

  var docNameEl = document.getElementById('docName');
  var docDirtyEl = document.getElementById('docDirty');
  var modesEl = document.getElementById('modes');
  var toolbarEl = document.getElementById('toolbar');
  var workspaceEl = document.getElementById('workspace');
  var editorPaneEl = document.getElementById('editorPane');
  var editorEl = document.getElementById('editor');
  var highlightEl = document.getElementById('highlight');
  var previewWrapEl = document.getElementById('previewWrap');
  var previewEl = document.getElementById('preview');
  var emptyEl = document.getElementById('empty');
  var dropMaskEl = document.getElementById('dropMask');
  var statusEl = document.getElementById('status');
  var metaEl = document.getElementById('meta');
  var pathInfoEl = document.getElementById('pathInfo');
  var toastEl = document.getElementById('toast');
  var openBtn = document.getElementById('openBtn');
  var saveBtn = document.getElementById('saveBtn');
  var exportBtn = document.getElementById('exportBtn');
  var printBtn = document.getElementById('printBtn');
  var settingsBtn = document.getElementById('settingsBtn');
  var settingsPanelEl = document.getElementById('settingsPanel');
  var emptyOpen = document.getElementById('emptyOpen');
  var emptyNew = document.getElementById('emptyNew');
  var extBannerEl = document.getElementById('extBanner');
  var extTextEl = document.getElementById('extText');
  var extReloadBtn = document.getElementById('extReload');
  var extIgnoreBtn = document.getElementById('extIgnore');
  var tocRailEl = document.getElementById('tocRail');
  var tocBtnEl = document.getElementById('tocBtn');
  var tocPanelEl = document.getElementById('tocPanel');
  var findBarEl = document.getElementById('findBar');
  var findInputEl = document.getElementById('findInput');
  var findCountEl = document.getElementById('findCount');
  var findCaseEl = document.getElementById('findCase');
  var findWholeEl = document.getElementById('findWhole');
  var findPrevEl = document.getElementById('findPrev');
  var findNextEl = document.getElementById('findNext');
  var findCloseEl = document.getElementById('findClose');
  var findLimitEl = document.getElementById('findLimit');

  var state = {
    mode: 'preview',
    path: '',
    name: '未命名.md',
    text: '',
    dirty: false,
    // 最后一次从磁盘拿到（或写回磁盘）的内容，用来发现外部修改
    lastDisk: '',
    // 磁盘上的字节数：超过阈值就把轮询放慢
    bytes: 0,
    saving: false,
    polling: false,
    composing: false
  };

  // ---------- 阅读设置 ----------

  var PREFS_KEY = 'efto.markdown.prefs.v1';
  var DEFAULTS = {
    theme: 'auto',
    fontSize: 15,
    measure: 'standard',
    lineHeight: 1.85,
    align: 'left',
    autosave: true
  };
  var LARGE_DOC = 200 * 1024;

  function loadPrefs() {
    var p = {
      theme: DEFAULTS.theme,
      fontSize: DEFAULTS.fontSize,
      measure: DEFAULTS.measure,
      lineHeight: DEFAULTS.lineHeight,
      align: DEFAULTS.align,
      autosave: DEFAULTS.autosave
    };
    try {
      var raw = window.localStorage.getItem(PREFS_KEY);
      if (!raw) return p;
      var o = JSON.parse(raw);
      if (!o || typeof o !== 'object') return p;
      if (o.theme === 'auto' || o.theme === 'light' || o.theme === 'dark' || o.theme === 'paper') {
        p.theme = o.theme;
      }
      if (o.fontSize === 15 || o.fontSize === 17 || o.fontSize === 19) p.fontSize = o.fontSize;
      if (o.measure === 'standard' || o.measure === 'wide' || o.measure === 'full') p.measure = o.measure;
      if (o.lineHeight === 1.65 || o.lineHeight === 1.85 || o.lineHeight === 2.1) p.lineHeight = o.lineHeight;
      if (o.align === 'left' || o.align === 'justify') p.align = o.align;
      if (typeof o.autosave === 'boolean') p.autosave = o.autosave;
    } catch (e) { /* 损坏或不可用时回退默认值 */ }
    return p;
  }

  function savePrefs() {
    try {
      window.localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
    } catch (e) { /* 隐私模式/配额：只保留内存态 */ }
  }

  function measureCss(v) {
    if (v === 'wide') return '1000px';
    if (v === 'full') return '100%';
    return '780px';
  }

  function resolveTheme(theme) {
    if (theme !== 'auto') return theme;
    try {
      if (host && typeof host.isDarkMode === 'function') {
        return host.isDarkMode() ? 'dark' : 'light';
      }
    } catch (e) { /* 无宿主时看媒体查询 */ }
    try {
      if (window.matchMedia) {
        return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
      }
    } catch (e) { /* 保底深色 */ }
    return 'dark';
  }

  function syncSettingsUI() {
    if (!settingsPanelEl) return;
    var opts = settingsPanelEl.querySelectorAll('.pref-opt');
    for (var i = 0; i < opts.length; i++) {
      var btn = opts[i];
      var key = btn.getAttribute('data-pref');
      var raw = btn.getAttribute('data-value');
      var val = raw;
      if (key === 'fontSize') val = parseInt(raw, 10);
      else if (key === 'lineHeight') val = parseFloat(raw);
      else if (key === 'autosave') val = raw === 'true';
      var on = prefs[key] === val;
      btn.classList.toggle('on', on);
      btn.setAttribute('aria-pressed', on ? 'true' : 'false');
    }
  }

  function applyPrefs() {
    var root = document.documentElement;
    root.dataset.theme = resolveTheme(prefs.theme);
    root.style.setProperty('--md-font-size', prefs.fontSize + 'px');
    root.style.setProperty('--md-measure', measureCss(prefs.measure));
    root.style.setProperty('--md-line-height', String(prefs.lineHeight));
    root.style.setProperty('--md-align', prefs.align);
    syncSettingsUI();
  }

  function setPref(key, value) {
    if (!(key in DEFAULTS)) return;
    if (key === 'theme' && value !== 'auto' && value !== 'light' && value !== 'dark' && value !== 'paper') return;
    if (key === 'fontSize' && value !== 15 && value !== 17 && value !== 19) return;
    if (key === 'measure' && value !== 'standard' && value !== 'wide' && value !== 'full') return;
    if (key === 'lineHeight' && value !== 1.65 && value !== 1.85 && value !== 2.1) return;
    if (key === 'align' && value !== 'left' && value !== 'justify') return;
    if (key === 'autosave' && typeof value !== 'boolean') return;
    prefs[key] = value;
    savePrefs();
    applyPrefs();
    if (key === 'measure' || key === 'fontSize' || key === 'lineHeight' || key === 'align') {
      invalidateLayout();
      layoutToc();
      updateTocActive();
    }
    if (key === 'autosave') {
      if (!prefs.autosave) clearTimeout(autosaveTimer);
      else if (state.dirty && state.path) scheduleAutosave();
    }
  }

  function setSettingsOpen(open) {
    if (!settingsPanelEl) return;
    settingsPanelEl.hidden = !open;
    settingsBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
    settingsBtn.classList.toggle('on', !!open);
  }

  var prefs = loadPrefs();
  window.__mdApplyPrefs = applyPrefs;

  // ---------- 小工具 ----------

  function toast(text, bad) {
    toastEl.textContent = text;
    toastEl.className = 'toast' + (bad ? ' bad' : '');
    toastEl.hidden = false;
    clearTimeout(toast._t);
    toast._t = setTimeout(function () { toastEl.hidden = true; }, 2200);
  }

  function setStatus(text, kind) {
    statusEl.textContent = text;
    statusEl.className = 'status' + (kind ? ' ' + kind : '');
  }

  function errText(e) {
    if (e && e.message) return e.message;
    return String(e == null ? '未知错误' : e);
  }

  function baseName(p) {
    var s = String(p || '');
    var i = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
    return i >= 0 ? s.slice(i + 1) : s;
  }

  function escapeHtml(s) {
    if (MD && MD.escapeHtml) return MD.escapeHtml(s);
    return String(s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function updateMeta() {
    var t = state.text;
    if (!t) {
      metaEl.textContent = '空';
      return;
    }
    var lines = t.split(/\r\n|\r|\n/).length;
    metaEl.textContent = t.length + ' 字符 · ' + lines + ' 行';
  }

  function updatePath() {
    pathInfoEl.textContent = state.path || '未保存';
    pathInfoEl.title = state.path || '';
  }

  function refreshTitle() {
    docNameEl.textContent = state.name;
    docNameEl.title = state.name;
    docDirtyEl.hidden = !state.dirty;
    document.title = state.name + (state.dirty ? ' *' : '');
  }

  function setDirty(v) {
    state.dirty = !!v;
    refreshTitle();
  }

  // ---------- 查找状态与辅助 ----------

  var find = {
    open: false,
    query: '',
    hits: [],
    current: -1,
    limit: false,
    timer: null
  };

  function updateFindCount() {
    if (!find.hits.length) findCountEl.textContent = '0/0';
    else findCountEl.textContent = (find.current + 1) + '/' + find.hits.length;
    findLimitEl.hidden = !find.limit;
  }

  function clearFindMarks() {
    var marks = previewEl.querySelectorAll('mark.find-hit');
    if (marks.length) {
      for (var i = 0; i < marks.length; i++) {
        var m = marks[i];
        var parent = m.parentNode;
        if (!parent) continue;
        while (m.firstChild) parent.insertBefore(m.firstChild, m);
        parent.removeChild(m);
      }
      try {
        previewEl.normalize();
      } catch (e) { /* 忽略规范化失败 */ }
    }
    find.hits = [];
    find.current = -1;
    find.limit = false;
    findCountEl.textContent = '0/0';
    findLimitEl.hidden = true;
  }

  // ---------- 渲染与模式 ----------

  function reconcilePreview(html) {
    var tpl = document.createElement('template');
    tpl.innerHTML = html;
    var nextNodes = Array.prototype.slice.call(tpl.content.childNodes);
    var oldNodes = Array.prototype.slice.call(previewEl.childNodes);
    var common = Math.min(oldNodes.length, nextNodes.length);
    for (var i = 0; i < common; i++) {
      if (!oldNodes[i].isEqualNode(nextNodes[i])) {
        previewEl.replaceChild(document.importNode(nextNodes[i], true), oldNodes[i]);
      }
    }
    if (nextNodes.length > oldNodes.length) {
      for (var j = oldNodes.length; j < nextNodes.length; j++) {
        previewEl.appendChild(document.importNode(nextNodes[j], true));
      }
    } else if (oldNodes.length > nextNodes.length) {
      for (var k = oldNodes.length - 1; k >= nextNodes.length; k--) {
        previewEl.removeChild(oldNodes[k]);
      }
    }
  }

  function renderPreview() {
    if (!MD) {
      setStatus('渲染器未加载', 'bad');
      toast('render.js 缺失或语法错误，无法渲染', true);
      return;
    }
    var prevCurrent = find.current;
    clearFindMarks();
    var html = '';
    if (state.text.trim()) {
      html = MD.renderMarkdown(state.text, {
        lineMap: true,
        anchors: true,
        codeHighlight: true,
        decorate: true
      });
    }
    reconcilePreview(html);
    layoutCache.blocks = null;
    rebuildToc();
    if (find.open && findInputEl.value) {
      runFind({ noScroll: true, keepCurrent: prevCurrent });
    }
    updateTocActive();
  }

  // ---------- 源码高亮（按行增量） ----------

  var lineCache = { raw: [], html: [], nodes: [], large: false };

  function sourceRawLines(src) {
    var text = String(src == null ? '' : src).replace(/\r\n?/g, '\n');
    var rows = text ? text.split('\n') : [];
    // 与旧行为一致：末尾换行额外保留一行，保持与 textarea 行高对齐
    if (src && /\n$/.test(src)) rows.push('');
    return rows;
  }

  // 高亮层逐行渲染成块：既能给每行着色，也能量出每行在编辑器里的真实偏移（折行也算准）
  function paintHighlight() {
    if (!highlightEl) return;
    try {
      var src = editorEl.value;
      var large = src.length > LARGE_DOC;
      var raw = sourceRawLines(src);
      var rows = null;
      if (!large && HL) rows = HL.highlightLines(src);
      var htmls = new Array(raw.length);
      for (var i = 0; i < raw.length; i++) {
        if (large || !rows) {
          htmls[i] = escapeHtml(raw[i] || '') || '\u200b';
        } else {
          htmls[i] = rows[i] || '\u200b';
        }
      }

      var nodes = lineCache.nodes;
      var oldLen = nodes.length;
      var minLen = Math.min(oldLen, raw.length);
      for (var j = 0; j < minLen; j++) {
        if (lineCache.raw[j] !== raw[j] || lineCache.html[j] !== htmls[j]) {
          nodes[j].innerHTML = htmls[j];
        }
      }
      if (raw.length > oldLen) {
        for (var a = oldLen; a < raw.length; a++) {
          var span = document.createElement('span');
          span.className = 'cline';
          span.setAttribute('data-line', String(a + 1));
          span.innerHTML = htmls[a];
          highlightEl.appendChild(span);
          nodes.push(span);
        }
      } else if (raw.length < oldLen) {
        for (var b = oldLen - 1; b >= raw.length; b--) {
          if (nodes[b].parentNode === highlightEl) highlightEl.removeChild(nodes[b]);
        }
        nodes.length = raw.length;
      }
      if (raw.length !== oldLen) {
        for (var c = 0; c < nodes.length; c++) {
          var lineNo = String(c + 1);
          if (nodes[c].getAttribute('data-line') !== lineNo) nodes[c].setAttribute('data-line', lineNo);
        }
      }
      lineCache.raw = raw;
      lineCache.html = htmls;
      lineCache.nodes = nodes;
      lineCache.large = large;
      highlightEl.dataset.large = large ? '1' : '0';
      highlightEl.scrollTop = editorEl.scrollTop;
      highlightEl.scrollLeft = editorEl.scrollLeft;
      layoutCache.lines = null;
    } catch (e) {
      // 着色失败不影响编辑，保留 textarea 的可用性
      highlightEl.textContent = editorEl.value;
      lineCache.raw = [];
      lineCache.html = [];
      lineCache.nodes = [];
      layoutCache.lines = null;
    }
  }

  // ---------- 左右滚动联动（仅编辑模式） ----------

  var layoutCache = { lines: null, blocks: null, lineCount: 0, at: 0 };
  // 程序化滚动时记下期望值，另一侧收到同样的滚动不再回推，避免两侧互相拉扯
  var expect = { editor: null, preview: null };

  function invalidateLayout() {
    layoutCache.lines = null;
    layoutCache.blocks = null;
  }

  // 元素相对滚动容器的内容坐标：rect 差值 + 当前 scrollTop，避免依赖 offsetParent 链
  function contentOffset(el, scroller) {
    return el.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
  }

  // 每行在编辑器里的内容坐标，按首行归零——「第 1 行」就对应 scrollTop = 0，
  // 免得多出来的上内边距把两侧位置顶偏。
  function lineTops() {
    if (layoutCache.lines) return layoutCache.lines;
    var rows = highlightEl ? highlightEl.querySelectorAll('.cline') : [];
    var tops = [];
    var base = rows.length ? contentOffset(rows[0], editorEl) : 0;
    for (var i = 0; i < rows.length; i++) {
      tops.push({
        top: contentOffset(rows[i], editorEl) - base,
        h: rows[i].getBoundingClientRect().height
      });
    }
    layoutCache.lines = tops;
    layoutCache.lineCount = tops.length;
    return tops;
  }

  // 预览里每个带 data-line 的块的内容坐标，同样按首块归零
  function blockTops() {
    if (layoutCache.blocks) return layoutCache.blocks;
    var els = previewEl.querySelectorAll('[data-line]');
    var list = [];
    var base = els.length ? contentOffset(els[0], previewWrapEl) : 0;
    for (var i = 0; i < els.length; i++) {
      list.push({
        line: +els[i].getAttribute('data-line'),
        top: contentOffset(els[i], previewWrapEl) - base,
        h: els[i].getBoundingClientRect().height
      });
    }
    layoutCache.blocks = list;
    return list;
  }

  // 编辑器滚动位置 -> 源码行坐标（0 基，带行内比例）
  function editorToLine() {
    var tops = lineTops();
    if (!tops.length) return 0;
    var y = editorEl.scrollTop;
    var lo = 0;
    var hi = tops.length - 1;
    while (lo < hi) {
      var mid = (lo + hi + 1) >> 1;
      if (tops[mid].top <= y) lo = mid;
      else hi = mid - 1;
    }
    var t = tops[lo];
    var ratio = t.h > 0 ? Math.min(1, Math.max(0, (y - t.top) / t.h)) : 0;
    return lo + ratio;
  }

  // 源码行坐标 -> 预览的滚动值
  function lineToPreviewScroll(pos) {
    var blocks = blockTops();
    if (!blocks.length) return null;
    var i = 0;
    while (i + 1 < blocks.length && blocks[i + 1].line - 1 <= pos) i++;
    var cur = blocks[i];
    var next = blocks[i + 1];
    if (!next) return cur.top;
    var span = next.line - cur.line;
    var ratio = span > 0 ? Math.min(1, Math.max(0, (pos - (cur.line - 1)) / span)) : 0;
    return cur.top + ratio * (next.top - cur.top);
  }

  // 预览滚动位置 -> 源码行坐标
  function previewToLine() {
    var blocks = blockTops();
    if (!blocks.length) return 0;
    var y = previewWrapEl.scrollTop;
    var i = 0;
    while (i + 1 < blocks.length && blocks[i + 1].top <= y) i++;
    var cur = blocks[i];
    var next = blocks[i + 1];
    if (!next) return cur.line - 1;
    var span = next.top - cur.top;
    var ratio = span > 0 ? Math.min(1, Math.max(0, (y - cur.top) / span)) : 0;
    return cur.line - 1 + ratio * (next.line - cur.line);
  }

  // 源码行坐标 -> 编辑器滚动值
  function lineToEditorScroll(pos) {
    var tops = lineTops();
    if (!tops.length) return null;
    var idx = Math.floor(pos);
    if (idx >= tops.length) return editorEl.scrollHeight;
    var t = tops[idx];
    return t.top + (pos - idx) * t.h;
  }

  function clampScroll(el, v) {
    var max = el.scrollHeight - el.clientHeight;
    return Math.max(0, Math.min(max, Math.round(v)));
  }

  function syncable() {
    return state.mode === 'split' && !previewWrapEl.hidden && !editorPaneEl.hidden;
  }

  // 从编辑器推到预览
  function pushToPreview() {
    if (!syncable()) return;
    var target = lineToPreviewScroll(editorToLine());
    if (target == null) return;
    var v = clampScroll(previewWrapEl, target);
    if (v === previewWrapEl.scrollTop) return;
    expect.preview = v;
    previewWrapEl.scrollTop = v;
  }

  // 从预览推到编辑器
  function pushToEditor() {
    if (!syncable()) return;
    var target = lineToEditorScroll(previewToLine());
    if (target == null) return;
    var v = clampScroll(editorEl, target);
    if (v === editorEl.scrollTop) return;
    expect.editor = v;
    editorEl.scrollTop = v;
    syncHighlightScroll();
  }

  function syncHighlightScroll() {
    if (!highlightEl) return;
    highlightEl.scrollTop = editorEl.scrollTop;
    highlightEl.scrollLeft = editorEl.scrollLeft;
  }

  // ---------- 查找 ----------

  function collectTextNodes(root) {
    var out = [];
    var walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, null);
    var n;
    while ((n = walker.nextNode())) {
      if (!n.nodeValue) continue;
      var p = n.parentNode;
      if (!p) continue;
      var tag = p.nodeName;
      if (tag === 'SCRIPT' || tag === 'STYLE') continue;
      out.push(n);
    }
    return out;
  }

  function isWordChar(ch) {
    return !!ch && /[A-Za-z0-9_\u4e00-\u9fff]/.test(ch);
  }

  function findInText(text, query, caseSensitive, whole) {
    var res = [];
    if (!query) return res;
    var hay = caseSensitive ? text : text.toLowerCase();
    var needle = caseSensitive ? query : query.toLowerCase();
    if (!needle) return res;
    var from = 0;
    while (true) {
      var idx = hay.indexOf(needle, from);
      if (idx < 0) break;
      var ok = true;
      if (whole) {
        if (isWordChar(needle.charAt(0)) && idx > 0 && isWordChar(text.charAt(idx - 1))) ok = false;
        var after = idx + needle.length;
        if (ok && isWordChar(needle.charAt(needle.length - 1)) &&
          after < text.length && isWordChar(text.charAt(after))) {
          ok = false;
        }
      }
      if (ok) res.push({ start: idx, end: idx + needle.length });
      from = idx + needle.length;
    }
    return res;
  }

  function scrollFindHit(el) {
    if (previewWrapEl.hidden) return;
    var rect = el.getBoundingClientRect();
    var wrapRect = previewWrapEl.getBoundingClientRect();
    var top = rect.top - wrapRect.top + previewWrapEl.scrollTop;
    var target = top - previewWrapEl.clientHeight / 2 + rect.height / 2;
    previewWrapEl.scrollTop = clampScroll(previewWrapEl, target);
  }

  function setCurrentFind(idx, scroll) {
    if (!find.hits.length) {
      find.current = -1;
      updateFindCount();
      return;
    }
    var n = find.hits.length;
    idx = ((idx % n) + n) % n;
    if (find.current >= 0 && find.hits[find.current]) {
      find.hits[find.current].classList.remove('current');
    }
    find.current = idx;
    var el = find.hits[idx];
    el.classList.add('current');
    updateFindCount();
    if (scroll) scrollFindHit(el);
  }

  function runFind(opts) {
    opts = opts || {};
    clearFindMarks();
    find.query = findInputEl.value;
    if (!find.query) {
      updateFindCount();
      return;
    }
    var caseSensitive = !!findCaseEl.checked;
    var whole = !!findWholeEl.checked;
    var nodes = collectTextNodes(previewEl);
    var remaining = 2000;
    var plan = [];
    var limit = false;
    for (var i = 0; i < nodes.length; i++) {
      var node = nodes[i];
      var text = node.nodeValue;
      var ms = findInText(text, find.query, caseSensitive, whole);
      if (!ms.length) continue;
      if (remaining <= 0) {
        limit = true;
        break;
      }
      if (ms.length > remaining) {
        ms = ms.slice(0, remaining);
        limit = true;
      }
      plan.push({ node: node, matches: ms });
      remaining -= ms.length;
      if (limit) break;
    }

    var hits = [];
    for (var p = 0; p < plan.length; p++) {
      var item = plan[p];
      var source = item.node;
      var srcText = source.nodeValue;
      var frag = document.createDocumentFragment();
      var pos = 0;
      for (var q = 0; q < item.matches.length; q++) {
        var m = item.matches[q];
        if (m.start > pos) frag.appendChild(document.createTextNode(srcText.slice(pos, m.start)));
        var mark = document.createElement('mark');
        mark.className = 'find-hit';
        mark.textContent = srcText.slice(m.start, m.end);
        frag.appendChild(mark);
        hits.push(mark);
        pos = m.end;
      }
      if (pos < srcText.length) frag.appendChild(document.createTextNode(srcText.slice(pos)));
      if (source.parentNode) source.parentNode.replaceChild(frag, source);
    }

    find.hits = hits;
    find.limit = limit;
    if (!hits.length) {
      find.current = -1;
      updateFindCount();
      return;
    }
    var start = 0;
    if (typeof opts.keepCurrent === 'number' && opts.keepCurrent >= 0) {
      start = Math.min(opts.keepCurrent, hits.length - 1);
    }
    find.current = -1;
    setCurrentFind(start, !opts.noScroll);
  }

  function stepFind(delta) {
    if (!find.hits.length) return;
    setCurrentFind(find.current + delta, true);
  }

  function openFind() {
    if (state.mode === 'source') {
      toast('源码模式下没有预览，请先切换到文档模式或编辑模式');
      return;
    }
    find.open = true;
    findBarEl.hidden = false;
    findInputEl.focus();
    try {
      findInputEl.select();
    } catch (e) { /* 忽略 */ }
    if (findInputEl.value) runFind({});
  }

  function closeFind() {
    clearTimeout(find.timer);
    find.open = false;
    findBarEl.hidden = true;
    clearFindMarks();
  }

  // ---------- 目录 ----------

  function tocHeadings() {
    return previewEl.querySelectorAll('h1, h2, h3, h4');
  }

  function setTocOpen(open) {
    tocPanelEl.hidden = !open;
    tocRailEl.className = 'toc-rail' + (open ? ' open' : '');
    tocBtnEl.setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  function hideToc() {
    setTocOpen(false);
    tocRailEl.hidden = true;
  }

  // 图标贴在版心右边缘上（一半在版心内、一半探到留白里），
  // right = 留白宽度 - 半个图标；窗口缩放、split 分栏、版心变宽都要重算。
  function layoutToc() {
    if (tocRailEl.hidden) return;
    var wrap = previewWrapEl.getBoundingClientRect();
    var paper = previewEl.getBoundingClientRect();
    var gap = paper.width ? wrap.right - paper.right : 0;
    tocRailEl.style.right = Math.max(0, Math.round(gap - 16)) + 'px';
  }

  // 渲染后重建：条目顺序就是 DOM 顺序，层级用左缩进体现
  function rebuildToc() {
    var heads = tocHeadings();
    if (!heads.length || previewWrapEl.hidden) {
      tocPanelEl.textContent = '';
      hideToc();
      return;
    }
    // 结构没变时保留展开状态，避免编辑时面板一闪一闪
    var wasOpen = tocPanelEl.hidden === false;
    tocPanelEl.textContent = '';
    for (var i = 0; i < heads.length; i++) {
      var lv = +heads[i].tagName.charAt(1);
      var item = document.createElement('button');
      item.type = 'button';
      item.className = 'toc-item lv-' + lv;
      item.style.paddingLeft = 8 + (lv - 1) * 12 + 'px';
      item.textContent = heads[i].textContent.trim() || '（无标题）';
      item.title = item.textContent;
      item.setAttribute('data-toc', String(i));
      if (heads[i].id) item.setAttribute('data-toc-id', heads[i].id);
      tocPanelEl.appendChild(item);
    }
    tocRailEl.hidden = false;
    setTocOpen(wasOpen);
    layoutToc();
  }

  function updateTocActive() {
    var items = tocPanelEl.querySelectorAll('.toc-item');
    if (!items.length) return;
    var heads = tocHeadings();
    var active = -1;
    if (heads.length && !previewWrapEl.hidden) {
      var wrapTop = previewWrapEl.getBoundingClientRect().top;
      for (var i = 0; i < heads.length; i++) {
        if (heads[i].getBoundingClientRect().top - wrapTop <= 24) active = i;
      }
    }
    for (var j = 0; j < items.length; j++) {
      var idx = +items[j].getAttribute('data-toc');
      items[j].classList.toggle('active', idx === active);
    }
  }

  function jumpToHeading(index) {
    var h = tocHeadings()[index];
    if (!h) return;
    var offset =
      h.getBoundingClientRect().top -
      previewWrapEl.getBoundingClientRect().top +
      previewWrapEl.scrollTop -
      12;
    previewWrapEl.scrollTop = offset > 0 ? offset : 0;
    updateTocActive();
  }

  function updateEmpty() {
    emptyEl.hidden = !(state.mode === 'preview' && !state.text.trim());
  }

  function schedulePreview() {
    clearTimeout(schedulePreview._t);
    var delay = state.text.length > LARGE_DOC ? 400 : 120;
    schedulePreview._t = setTimeout(function () {
      renderPreview();
    }, delay);
  }

  function switchMode(next) {
    if (next !== 'preview' && next !== 'source' && next !== 'split') return;
    state.mode = next;

    var items = modesEl.querySelectorAll('.seg-item');
    for (var i = 0; i < items.length; i++) {
      items[i].className =
        'seg-item' + (items[i].getAttribute('data-mode') === next ? ' on' : '');
    }

    var showEditor = next !== 'preview';
    var showPreview = next !== 'source';
    workspaceEl.setAttribute('data-mode', next);
    toolbarEl.hidden = !showEditor;
    editorPaneEl.hidden = !showEditor;
    previewWrapEl.hidden = !showPreview;

    if (showEditor) {
      editorEl.value = state.text;
      paintHighlight();
      editorEl.focus();
      // 切模式不该把文档拽到末尾：显式把两侧滚回顶部再重算对齐
      editorEl.scrollTop = 0;
      syncHighlightScroll();
      previewWrapEl.scrollTop = 0;
    }
    if (showPreview) renderPreview();
    else hideToc();
    if (next === 'source' && find.open) closeFind();
    updateEmpty();
    // 切进编辑模式：把预览对齐到源码当前所在位置
    if (next === 'split') pushToPreview();
    if (showPreview) {
      layoutToc();
      updateTocActive();
    }
  }

  function applyDoc(path, content, dirty, bytes) {
    clearFindMarks();
    state.path = path || '';
    state.name = state.path ? baseName(state.path) : '未命名.md';
    state.text = content || '';
    state.lastDisk = state.text;
    state.bytes = typeof bytes === 'number' ? bytes : 0;
    editorEl.value = state.text;
    paintHighlight();
    setDirty(!!dirty);
    updatePath();
    updateMeta();
    updateEmpty();
    hideExtBanner();
    if (state.mode !== 'source') renderPreview();
  }

  function confirmDiscard() {
    if (!state.dirty) return true;
    return window.confirm('当前文档有未保存的修改，继续会丢弃它们。');
  }

  // ---------- 自动保存 ----------

  var autosaveTimer = null;

  function scheduleAutosave() {
    clearTimeout(autosaveTimer);
    if (!prefs.autosave || !state.path || !state.dirty || state.composing) return;
    autosaveTimer = setTimeout(function () {
      autosaveTimer = null;
      if (!prefs.autosave || !state.path || !state.dirty || state.composing || state.saving) return;
      save(true);
    }, 1500);
  }

  // ---------- 外部修改检测 ----------

  function hideExtBanner() {
    extBannerEl.hidden = true;
  }

  function showExtBanner(text) {
    extTextEl.textContent = text;
    extBannerEl.hidden = false;
  }

  // 2s 读一次当前文件比对内容：没变化时只花一次小文件读取，比 mtime 判断更准。
  // 超过阈值的大文件每次都要整份读 + 跨 IPC 拷贝，放慢到 10s。
  var POLL_FAST_MS = 2000;
  var POLL_SLOW_MS = 10000;
  var POLL_SLOW_BYTES = 2 * 1024 * 1024;

  function schedulePoll() {
    clearTimeout(schedulePoll._t);
    schedulePoll._t = setTimeout(function () {
      pollDisk();
      schedulePoll();
    }, state.bytes > POLL_SLOW_BYTES ? POLL_SLOW_MS : POLL_FAST_MS);
  }

  function applyDocKeepScroll(path, content, bytes) {
    var p = previewWrapEl.scrollTop;
    var e = editorEl.scrollTop;
    applyDoc(path, content, false, bytes);
    previewWrapEl.scrollTop = p;
    editorEl.scrollTop = e;
    syncHighlightScroll();
    expect.preview = previewWrapEl.scrollTop;
    expect.editor = editorEl.scrollTop;
    updateTocActive();
  }

  function pollDisk() {
    // 窗口隐藏时不读盘；回到前台由 visibilitychange 立刻补一次
    if (document.visibilityState === 'hidden') return;
    if (!state.path || state.polling || state.saving) return;
    if (!host || !host.file || !host.file.read) return;
    var path = state.path;
    state.polling = true;
    host.file.read(path)
      .then(function (res) {
        state.polling = false;
        state.bytes = res.bytes;
        if (state.path !== path || state.saving) return;
        if (res.content === state.lastDisk) return;
        if (!state.dirty) {
          // 没有未保存的修改：自动刷新，保留阅读位置
          applyDocKeepScroll(res.path || path, res.content, res.bytes);
          setStatus('已自动重新加载', 'ok');
          toast('已自动重新加载');
          return;
        }
        // 有未保存修改：记成新基线，同一个改动不反复提示，由用户决定
        state.lastDisk = res.content;
        showExtBanner(
          state.dirty
            ? '文件已被其他程序修改，重新加载会丢弃当前未保存的修改。'
            : '文件已被其他程序修改。'
        );
      })
      .catch(function () {
        // 文件被删除或权限变化时不打扰编辑，下次轮询再试
        state.polling = false;
      });
  }

  function reloadFromDisk() {
    if (!state.path) return;
    if (!confirmDiscard()) return;
    host.file.read(state.path)
      .then(function (res) {
        applyDocKeepScroll(res.path || state.path, res.content, res.bytes);
        setStatus('已重新加载 ' + baseName(res.path), 'ok');
        toast('已重新加载');
      })
      .catch(function (e) {
        toast('重新加载失败：' + errText(e), true);
      });
  }

  // ---------- 打开与保存 ----------

  function loadPath(p) {
    if (!host || !host.file || !host.file.read) {
      toast('当前环境不支持读取文件', true);
      return;
    }
    host.file.read(p)
      .then(function (res) {
        applyDoc(res.path, res.content, false, res.bytes);
        setStatus('已打开 ' + baseName(res.path), 'ok');
      })
      .catch(function (e) {
        setStatus('读取失败', 'bad');
        toast('读取失败：' + errText(e), true);
      });
  }

  function openFile() {
    if (!confirmDiscard()) return;
    if (!host || !host.pickFiles) {
      toast('当前环境不支持选择文件', true);
      return;
    }
    host.pickFiles()
      .then(function (paths) {
        if (!paths || !paths.length) return;
        loadPath(paths[0]);
      })
      .catch(function (e) {
        toast('选择文件失败：' + errText(e), true);
      });
  }

  function newDoc() {
    if (!confirmDiscard()) return;
    applyDoc('', '', false);
    switchMode('source');
    setStatus('新建空白文档');
  }

  function save(auto) {
    auto = !!auto;
    clearTimeout(autosaveTimer);
    if (!host || !host.file || !host.file.write) {
      if (!auto) toast('当前环境不支持保存文件', true);
      return;
    }
    if (!state.path) {
      if (auto) return;
      saveAs();
      return;
    }
    if (state.saving) return;
    var text = state.text;
    state.saving = true;
    host.file.write(state.path, text)
      .then(function (res) {
        state.saving = false;
        state.lastDisk = text;
        state.bytes = res.bytes;
        if (state.text === text) setDirty(false);
        else scheduleAutosave();
        hideExtBanner();
        if (auto) {
          setStatus('已自动保存', 'ok');
        } else {
          setStatus('已保存 ' + baseName(res.path), 'ok');
          toast('已保存');
        }
      })
      .catch(function (e) {
        state.saving = false;
        if (auto) {
          // 自动保存失败不弹 toast，也不循环重试；状态栏标红并保留 dirty
          setStatus('自动保存失败：' + errText(e), 'bad');
        } else {
          setStatus('保存失败', 'bad');
          toast('保存失败：' + errText(e), true);
        }
      });
  }

  function saveAs() {
    clearTimeout(autosaveTimer);
    if (!host || !host.file || !host.file.saveAs) {
      toast('当前环境不支持保存文件', true);
      return;
    }
    var text = state.text;
    state.saving = true;
    host.file.saveAs(state.name, text)
      .then(function (p) {
        state.saving = false;
        if (!p) {
          setStatus('已取消保存');
          return;
        }
        state.path = p;
        state.name = baseName(p);
        state.lastDisk = text;
        if (state.text === text) setDirty(false);
        hideExtBanner();
        updatePath();
        setStatus('已保存到 ' + p, 'ok');
        toast('已保存');
        if (state.dirty) scheduleAutosave();
      })
      .catch(function (e) {
        state.saving = false;
        setStatus('保存失败', 'bad');
        toast('保存失败：' + errText(e), true);
      });
  }

  // ---------- 导出与打印 ----------

  var EXPORT_CSS = [
    'body{margin:0;padding:48px 28px;background:#fff;color:#1a1e28;',
    'font:15px/1.85 -apple-system,"Segoe UI","Microsoft YaHei",sans-serif;}',
    'article{max-width:780px;margin:0 auto;word-wrap:break-word;overflow-wrap:anywhere;}',
    'h1,h2,h3,h4,h5,h6{margin:1.6em 0 .6em;line-height:1.35;font-weight:650;}',
    'h1{font-size:1.85em;}h2{font-size:1.45em;}h3{font-size:1.22em;}',
    'h1,h2{padding-bottom:.3em;border-bottom:1px solid #e2e6ee;}',
    'p{margin:.85em 0;}a{color:#3b6fe0;text-decoration:none;}',
    'ul,ol{margin:.8em 0;padding-left:1.6em;}li{margin:.28em 0;}',
    'li.task{list-style:none;margin-left:-1.4em;}li.task input{margin-right:6px;}',
    'blockquote{margin:1em 0;padding:2px 16px;border-left:3px solid #b9c8ea;',
    'background:#f3f6fd;border-radius:0 8px 8px 0;color:#3f4657;}',
    'blockquote.alert{padding:8px 16px 10px;border-left-width:4px;}',
    'blockquote.alert .alert-title{margin:0 0 4px;font-size:.86em;font-weight:700;',
    'letter-spacing:.04em;text-transform:uppercase;color:#3b6fe0;}',
    'mark{padding:0 3px;border-radius:3px;background:#fff1a8;color:inherit;}',
    'code{padding:2px 6px;border-radius:5px;background:#f2f4f8;',
    'font:.9em/1.6 "Cascadia Code","Consolas",monospace;}',
    'pre{margin:1em 0;padding:14px 18px;overflow-x:auto;border-radius:9px;',
    'background:#f2f4f8;border:1px solid #e2e6ee;}',
    'pre code{padding:0;background:transparent;font-size:12.5px;line-height:1.7;}',
    'table{width:100%;margin:1em 0;border-collapse:collapse;font-size:.94em;}',
    'th,td{padding:7px 12px;border:1px solid #d8dee9;}th{background:#f2f4f8;}',
    'hr{margin:1.8em 0;border:0;border-top:1px solid #d8dee9;}',
    'img{max-width:100%;border-radius:8px;}',
    'del{color:#8d95a8;}',
    '.frontmatter{margin:0 0 1.5em;border:1px solid #e2e6ee;border-radius:10px;',
    'background:#f8fafc;overflow:hidden;font-size:.88em;line-height:1.65;text-align:left;}',
    '.fm-head{display:flex;align-items:center;gap:8px;padding:6px 14px;',
    'border-bottom:1px solid #e2e6ee;color:#7a8397;font-size:11px;font-weight:600;',
    'letter-spacing:.06em;text-transform:uppercase;}',
    '.fm-badge{padding:1px 6px;border-radius:4px;background:#eaf1ff;color:#3b6fe0;',
    'font-size:10px;letter-spacing:.04em;}',
    '.fm-list{margin:0;padding:4px 0;}',
    '.fm-row{display:grid;grid-template-columns:minmax(76px,24%) minmax(0,1fr);gap:0 16px;',
    'padding:5px 14px;}.fm-row+.fm-row{border-top:1px solid #e8ecf3;}',
    '.fm-row dt{color:#3f4657;font-family:"Cascadia Code","Consolas",monospace;',
    'font-size:.92em;font-weight:600;overflow-wrap:anywhere;}',
    '.fm-row dd{margin:0;min-width:0;overflow-wrap:anywhere;}',
    '.fm-str{white-space:pre-wrap;}.fm-empty{color:#8d95a8;}',
    '.fm-tags{display:flex;flex-wrap:wrap;gap:5px;}',
    '.fm-tag{padding:1px 8px;border-radius:999px;border:1px solid #b9c8ea;',
    'background:#eef3fe;color:#2f5fcc;line-height:1.55;}',
    '.fm-nested{display:grid;gap:3px;}',
    '.fm-sub{display:grid;grid-template-columns:minmax(60px,max-content) minmax(0,1fr);gap:0 10px;}',
    '.fm-sub-key{color:#7a8397;font-family:"Cascadia Code","Consolas",monospace;font-size:.92em;}',
    '.fm-block{white-space:pre-wrap;font:.92em/1.7 "Cascadia Code","Consolas",monospace;color:#3f4657;}',
    '.fm-fallback pre,pre.fm-raw{margin:0;padding:12px 14px;border:0;border-radius:0;background:transparent;}',
    '.tok-com{color:#7a8397;font-style:italic;}.tok-str{color:#1f8a5b;}',
    '.tok-num{color:#b35c00;}.tok-kw{color:#2f5fcc;font-weight:600;}',
    '.tok-lit{color:#9a3fb5;}.tok-fn{color:#2a63b8;}.tok-var{color:#b35c00;}',
    '.tok-op{color:#5d6678;}.tok-punc{color:#5d6678;}.tok-tag{color:#2f5fcc;}',
    '.tok-attr{color:#9a6b2f;}.tok-prop{color:#2f5fcc;}',
    '.fn-ref{font-size:.78em;vertical-align:super;}',
    '.footnotes{margin-top:2em;padding-top:.8em;border-top:1px solid #d8dee9;',
    'color:#3f4657;font-size:.92em;}',
    '@media print{body{padding:0;}}'
  ].join('');

  function exportName() {
    var n = state.name || 'untitled.md';
    if (/\.(md|markdown|txt)$/i.test(n)) return n.replace(/\.(md|markdown|txt)$/i, '') + '.html';
    if (!/\.[a-z0-9]+$/i.test(n)) return n + '.html';
    return n;
  }

  function buildExportHtml() {
    var title = state.name.replace(/\.(md|markdown|txt|html?)$/i, '') || 'Markdown';
    var esc = MD && MD.escapeHtml ? MD.escapeHtml : function (s) { return String(s); };
    return '<!doctype html>\n<html lang="zh-CN">\n<head>\n<meta charset="utf-8">\n' +
      '<meta name="viewport" content="width=device-width, initial-scale=1">\n' +
      '<title>' + esc(title) + '</title>\n<style>\n' + EXPORT_CSS + '\n</style>\n</head>\n' +
      '<body>\n<article>\n' + MD.renderMarkdown(state.text, { codeHighlight: true }) + '\n</article>\n</body>\n</html>\n';
  }

  function exportHtml() {
    if (!state.text.trim()) {
      toast('没有可导出的内容', true);
      return;
    }
    if (!MD) {
      toast('渲染器未加载，无法导出', true);
      return;
    }
    if (!host || !host.file || !host.file.saveAs) {
      toast('当前环境不支持导出文件', true);
      return;
    }
    host.file.saveAs(exportName(), buildExportHtml())
      .then(function (p) {
        if (!p) return;
        setStatus('已导出 ' + baseName(p), 'ok');
        toast('已导出 ' + baseName(p));
      })
      .catch(function (e) {
        setStatus('导出失败', 'bad');
        toast('导出失败：' + errText(e), true);
      });
  }

  function printDoc() {
    if (!state.text.trim()) {
      toast('没有可打印的内容', true);
      return;
    }
    switchMode('preview');
    setTimeout(function () {
      try {
        window.print();
      } catch (e) {
        toast('打印失败：' + errText(e) + '，可先导出 HTML 再打印', true);
      }
    }, 80);
  }

  // ---------- 插入与编辑操作 ----------

  var applyingEdit = false;

  function replaceSelection(start, end, text, selStart, selEnd) {
    editorEl.focus();
    try {
      editorEl.setSelectionRange(start, end);
    } catch (e) { /* 忽略无效选区 */ }
    var ok = false;
    applyingEdit = true;
    try {
      ok = document.execCommand('insertText', false, text);
    } catch (e) {
      ok = false;
    }
    applyingEdit = false;
    if (!ok) {
      var v = editorEl.value;
      editorEl.value = v.slice(0, start) + text + v.slice(end);
    }
    var s = typeof selStart === 'number' ? selStart : start + text.length;
    var e2 = typeof selEnd === 'number' ? selEnd : s;
    try {
      editorEl.setSelectionRange(s, e2);
    } catch (err) { /* 忽略 */ }
    afterInsert();
  }

  function afterInsert() {
    state.text = editorEl.value;
    setDirty(true);
    updateMeta();
    paintHighlight();
    if (state.mode === 'split') schedulePreview();
    scheduleAutosave();
  }

  function surround(before, after, placeholder) {
    var s = editorEl.selectionStart;
    var e = editorEl.selectionEnd;
    var v = editorEl.value;
    var sel = v.slice(s, e);
    if (!sel) sel = placeholder || '';
    var text = before + sel + after;
    replaceSelection(s, e, text, s + before.length, s + before.length + sel.length);
  }

  function prefixLines(prefix) {
    var s = editorEl.selectionStart;
    var e = editorEl.selectionEnd;
    var v = editorEl.value;
    var start = v.lastIndexOf('\n', s - 1) + 1;
    var end = v.indexOf('\n', e);
    if (end < 0) end = v.length;
    var lines = v.slice(start, end).split('\n');
    var replaced = lines
      .map(function (line, i) {
        return (typeof prefix === 'function' ? prefix(i) : prefix) + line;
      })
      .join('\n');
    replaceSelection(start, end, replaced, start, start + replaced.length);
  }

  function insertBlock(block) {
    var s = editorEl.selectionStart;
    var e = editorEl.selectionEnd;
    var v = editorEl.value;
    var before = v.slice(0, s);
    var after = v.slice(e);
    var text = block;
    if (before && !/\n$/.test(before)) text = '\n' + text;
    if (after && !/^\n/.test(after)) text = text + '\n';
    var caret = before.length + text.length;
    replaceSelection(s, e, text, caret, caret);
  }

  function applyEditorOp(op) {
    if (!op) return;
    if (op.value === editorEl.value) {
      try {
        editorEl.setSelectionRange(op.start, op.end);
      } catch (e) { /* 忽略 */ }
      return;
    }
    replaceSelection(op.from, op.to, op.insert, op.start, op.end);
  }

  function runAction(act) {
    switch (act) {
      case 'h1': prefixLines('# '); break;
      case 'h2': prefixLines('## '); break;
      case 'h3': prefixLines('### '); break;
      case 'bold': surround('**', '**', '粗体'); break;
      case 'italic': surround('*', '*', '斜体'); break;
      case 'strike': surround('~~', '~~', '删除线'); break;
      case 'code': surround('`', '`', '代码'); break;
      case 'ul': prefixLines('- '); break;
      case 'ol': prefixLines(function (i) { return (i + 1) + '. '; }); break;
      case 'task': prefixLines('- [ ] '); break;
      case 'quote': prefixLines('> '); break;
      case 'link': surround('[', '](https://)', '链接文字'); break;
      case 'image': surround('![', '](https://)', '图片描述'); break;
      case 'table': insertBlock('| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |'); break;
      case 'codeblock': surround('```\n', '\n```', ''); break;
      case 'hr': insertBlock('---'); break;
    }
  }

  // ---------- 事件 ----------

  modesEl.addEventListener('click', function (e) {
    var t = e.target;
    if (!t || !t.getAttribute) return;
    var mode = t.getAttribute('data-mode');
    if (mode) switchMode(mode);
  });

  toolbarEl.addEventListener('click', function (e) {
    var btn = e.target && e.target.closest ? e.target.closest('button[data-act]') : null;
    if (!btn) return;
    runAction(btn.getAttribute('data-act'));
  });

  editorEl.addEventListener('input', function () {
    if (applyingEdit) return;
    state.text = editorEl.value;
    setDirty(true);
    updateMeta();
    paintHighlight();
    if (state.mode === 'split') schedulePreview();
    scheduleAutosave();
  });

  editorEl.addEventListener('compositionstart', function () {
    state.composing = true;
  });

  editorEl.addEventListener('compositionend', function () {
    state.composing = false;
    scheduleAutosave();
  });

  editorEl.addEventListener('scroll', function () {
    syncHighlightScroll();
    // 程序化滚动（由预览推过来）不再回推，避免两侧拉扯
    if (expect.editor != null && Math.abs(editorEl.scrollTop - expect.editor) <= 1) {
      expect.editor = null;
      return;
    }
    expect.editor = null;
    pushToPreview();
  });

  previewWrapEl.addEventListener('scroll', function () {
    updateTocActive();
    if (expect.preview != null && Math.abs(previewWrapEl.scrollTop - expect.preview) <= 1) {
      expect.preview = null;
      return;
    }
    expect.preview = null;
    pushToEditor();
  });

  // 尺寸变化后行高/块高都会变，缓存必须作废
  window.addEventListener('resize', function () {
    invalidateLayout();
    layoutToc();
    updateTocActive();
  });

  editorEl.addEventListener('keydown', function (e) {
    if (e.isComposing || state.composing) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Enter' && !e.shiftKey) {
      if (!EOps || typeof EOps.handleEnter !== 'function') return;
      var enterOp = EOps.handleEnter(editorEl.value, editorEl.selectionStart, editorEl.selectionEnd);
      if (enterOp) {
        e.preventDefault();
        applyEditorOp(enterOp);
      }
      return;
    }
    if (e.key === 'Tab') {
      if (!EOps || typeof EOps.handleTab !== 'function') return;
      var tabOp = EOps.handleTab(
        editorEl.value,
        editorEl.selectionStart,
        editorEl.selectionEnd,
        e.shiftKey
      );
      if (tabOp) {
        e.preventDefault();
        applyEditorOp(tabOp);
      }
    }
  });

  openBtn.addEventListener('click', openFile);
  saveBtn.addEventListener('click', save);
  exportBtn.addEventListener('click', exportHtml);
  printBtn.addEventListener('click', printDoc);
  emptyOpen.addEventListener('click', openFile);
  emptyNew.addEventListener('click', newDoc);
  extReloadBtn.addEventListener('click', reloadFromDisk);
  extIgnoreBtn.addEventListener('click', hideExtBanner);

  // 设置面板
  settingsBtn.addEventListener('click', function () {
    setSettingsOpen(settingsPanelEl.hidden);
  });
  settingsPanelEl.addEventListener('click', function (e) {
    var btn = e.target && e.target.closest ? e.target.closest('.pref-opt') : null;
    if (!btn) return;
    var key = btn.getAttribute('data-pref');
    var raw = btn.getAttribute('data-value');
    var val = raw;
    if (key === 'fontSize') val = parseInt(raw, 10);
    else if (key === 'lineHeight') val = parseFloat(raw);
    else if (key === 'autosave') val = raw === 'true';
    setPref(key, val);
  });
  document.addEventListener('mousedown', function (e) {
    if (settingsPanelEl.hidden) return;
    var t = e.target;
    if (settingsPanelEl.contains(t) || settingsBtn.contains(t)) return;
    setSettingsOpen(false);
  });

  // 查找条
  findInputEl.addEventListener('input', function () {
    clearTimeout(find.timer);
    find.timer = setTimeout(function () {
      if (find.open) runFind({});
    }, 80);
  });
  findInputEl.addEventListener('keydown', function (e) {
    if (e.isComposing) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      stepFind(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      closeFind();
    }
  });
  findCaseEl.addEventListener('change', function () {
    if (find.open) runFind({});
  });
  findWholeEl.addEventListener('change', function () {
    if (find.open) runFind({});
  });
  findPrevEl.addEventListener('click', function () { stepFind(-1); });
  findNextEl.addEventListener('click', function () { stepFind(1); });
  findCloseEl.addEventListener('click', closeFind);

  // 目录：移入展开、移出收起；点图标切换；Esc 收起
  tocRailEl.addEventListener('mouseenter', function () { setTocOpen(true); });
  tocRailEl.addEventListener('mouseleave', function () { setTocOpen(false); });
  tocBtnEl.addEventListener('click', function () {
    setTocOpen(tocPanelEl.hidden);
  });
  tocPanelEl.addEventListener('click', function (e) {
    var btn = e.target && e.target.closest ? e.target.closest('[data-toc]') : null;
    if (!btn) return;
    jumpToHeading(+btn.getAttribute('data-toc'));
    setTocOpen(false);
  });

  // 窗口缩放 / 分栏变化后图标要重新贴回版心边缘
  if (typeof ResizeObserver === 'function') {
    new ResizeObserver(function () {
      layoutToc();
      updateTocActive();
    }).observe(previewWrapEl);
  }

  // 预览里的代码复制与链接
  previewEl.addEventListener('click', function (e) {
    var copyBtn = e.target && e.target.closest ? e.target.closest('[data-copy-code]') : null;
    if (copyBtn) {
      e.preventDefault();
      var block = copyBtn.closest ? copyBtn.closest('.code-block') : null;
      var codeEl = block ? block.querySelector('pre code') : null;
      var text = codeEl ? codeEl.textContent : '';
      var done = function () {
        var old = copyBtn.textContent;
        copyBtn.textContent = '已复制';
        copyBtn.classList.add('copied');
        setTimeout(function () {
          if (!copyBtn.isConnected) return;
          copyBtn.textContent = old || '复制';
          copyBtn.classList.remove('copied');
        }, 1500);
      };
      var failed = function () {
        toast('复制失败', true);
      };
      var hostOk = false;
      if (host && typeof host.copyText === 'function') {
        try {
          hostOk = !!host.copyText(text);
        } catch (err) {
          hostOk = false;
        }
      }
      if (hostOk) {
        done();
        return;
      }
      if (window.navigator && navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
        navigator.clipboard.writeText(text).then(done, failed);
      } else {
        failed();
      }
      return;
    }

    var a = e.target && e.target.closest ? e.target.closest('a') : null;
    if (!a) return;
    var href = a.getAttribute('href') || '';
    if (!href) return;
    if (href.charAt(0) === '#') {
      e.preventDefault();
      if (href.length < 2) return;
      var id = href.slice(1);
      try {
        id = decodeURIComponent(id);
      } catch (err) { /* 保留原样 */ }
      var target = null;
      var withId = previewEl.querySelectorAll('[id]');
      for (var i = 0; i < withId.length; i++) {
        if (withId[i].id === id) {
          target = withId[i];
          break;
        }
      }
      if (!target) {
        var byId = document.getElementById(id);
        if (byId && previewEl.contains(byId)) target = byId;
      }
      if (target) {
        var offset =
          target.getBoundingClientRect().top -
          previewWrapEl.getBoundingClientRect().top +
          previewWrapEl.scrollTop -
          12;
        previewWrapEl.scrollTop = offset > 0 ? offset : 0;
        updateTocActive();
      }
      return;
    }
    e.preventDefault();
    if (/^(https?:|mailto:)/i.test(href)) {
      if (host && host.openExternal) {
        host.openExternal(href).catch(function (err) {
          toast('打开链接失败：' + errText(err), true);
        });
      }
      return;
    }
    toast('相对链接无法直接打开：' + href, true);
  });

  document.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      if (find.open) {
        e.preventDefault();
        closeFind();
        return;
      }
      if (!settingsPanelEl.hidden) {
        setSettingsOpen(false);
        return;
      }
      if (!tocPanelEl.hidden) setTocOpen(false);
      return;
    }
    if (!(e.ctrlKey || e.metaKey)) return;
    var k = String(e.key || '').toLowerCase();
    if (k === 's') {
      e.preventDefault();
      if (e.shiftKey) saveAs();
      else save();
    } else if (k === 'o') {
      e.preventDefault();
      openFile();
    } else if (k === 'p') {
      e.preventDefault();
      printDoc();
    } else if (k === 'e') {
      e.preventDefault();
      switchMode(
        state.mode === 'preview' ? 'split' : state.mode === 'split' ? 'source' : 'preview'
      );
    } else if (k === 'f') {
      e.preventDefault();
      openFind();
    }
  });

  // 默认拖放会让 webview 直接导航到文件，这里统一吞掉，改用宿主事件
  document.addEventListener('dragover', function (e) { e.preventDefault(); });
  document.addEventListener('drop', function (e) { e.preventDefault(); });

  if (host && host.onFileDrag) {
    host.onFileDrag(function (inside) {
      dropMaskEl.hidden = !inside;
    });
  }

  if (host && host.onFileDrop) {
    host.onFileDrop(function (paths) {
      dropMaskEl.hidden = true;
      if (!paths || !paths.length) return;
      if (!confirmDiscard()) return;
      loadPath(paths[0]);
    });
  }

  if (host && host.onMessage) {
    host.onMessage('seed', function (data) {
      var text = data && typeof data.text === 'string' ? data.text : '';
      if (!text.trim() || state.text.trim()) return;
      applyDoc('', text, true);
      switchMode('source');
      setStatus('已载入输入内容');
    });
    // 资源管理器「打开方式」传来的文件
    host.onMessage('open-file', function (data) {
      var p = data && typeof data.path === 'string' ? data.path : '';
      if (!p) return;
      if (!confirmDiscard()) return;
      loadPath(p);
    });
  }

  // ---------- 初始化 ----------

  applyPrefs();
  applyDoc('', '', false);
  switchMode('preview');
  schedulePoll();
  // 从后台回来立刻补一次检查，隐藏期间落下的改动不用等下一个周期
  document.addEventListener('visibilitychange', function () {
    if (document.visibilityState === 'visible') {
      pollDisk();
      schedulePoll();
    }
  });

  if (host && host.ipcMessage) {
    host.ipcMessage('init', {}).catch(function () {
      // 握手失败不影响本地编辑，只是拿不到触发词后的初始内容
    });
  }
})();
