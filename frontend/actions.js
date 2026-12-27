// 通用动作窗口：展示抓取到的选中文本，并执行复制 / 粘贴 / 搜索 / 打开 / JSON 格式化压缩。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var textEl = document.getElementById('text');
  var emptyEl = document.getElementById('empty');
  var listEl = document.getElementById('list');
  var statusEl = document.getElementById('status');
  var previewWrap = document.getElementById('previewWrap');
  var previewEl = document.getElementById('preview');
  var previewHintEl = document.getElementById('previewHint');

  var META = {
    copy: { title: 'actions.copy', hint: 'actions.copyHint' },
    paste: { title: 'actions.paste', hint: 'actions.pasteHint' },
    web: { title: 'actions.web', hint: 'actions.webHint' },
    translate: { title: 'actions.translate', hint: 'actions.translateHint' },
    ai: { title: 'actions.ai', hint: 'actions.aiHint' },
    open: { title: 'actions.open', hint: 'actions.openHint' },
    preview: { title: 'actions.preview', hint: 'actions.previewHint' },
    copy_path: { title: 'actions.copyPath', hint: 'actions.copyPathHint' },
    reveal: { title: 'actions.reveal', hint: 'actions.revealHint' },
    'json.pretty': { title: 'actions.json.pretty', hint: 'actions.json.prettyHint' },
    'json.compact': { title: 'actions.json.compact', hint: 'actions.json.compactHint' }
  };
  // 选中即处理（spec 2026-12-27-selection-json）：这两项先出预览、再 Enter 复制
  var PREVIEW_ACTIONS = { 'json.pretty': 1, 'json.compact': 1 };
  // 渲染与键盘共用同一份可见动作列表（未知 id 不会让键盘执行到看不见的动作）
  var ids = [];
  // 上下文会话的不透明引用（执行时回传校验；取消后宿主的旧引用立即失效）
  var contextId = 0;
  // 预览状态：previewAction 非空表示正在看某次处理的结果
  var previewAction = '';
  var previewOpen = false;
  var busy = false;

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error('Tauri IPC 未就绪'));
    }
    return I.invoke(cmd, payload || {});
  }

  function t(key) {
    if (window.eftoI18n && typeof window.eftoI18n.t === 'function') {
      return window.eftoI18n.t(key);
    }
    return key;
  }

  function listen(name, handler) {
    if (!I || !I.transformCallback) return;
    var cb = I.transformCallback(function (ev) {
      var p = ev && ev.payload;
      if (typeof p === 'string') { try { p = JSON.parse(p); } catch (e) { /* 原样 */ } }
      handler(p);
    }, false);
    invoke('plugin:event|listen', {
      event: name,
      target: { kind: 'Any' },
      handler: cb
    });
  }

  function closePreview() {
    previewOpen = false;
    previewAction = '';
    previewWrap.hidden = true;
    previewEl.hidden = true;
    previewEl.textContent = '';
    if (previewHintEl) previewHintEl.hidden = true;
    listEl.hidden = false;
  }

  function showPreview(action, text) {
    previewAction = action;
    previewOpen = true;
    // 纯文本展示：textContent，不用 innerHTML
    previewEl.textContent = text;
    previewEl.hidden = false;
    previewWrap.hidden = false;
    if (previewHintEl) previewHintEl.hidden = false;
    listEl.hidden = true;
  }

  function render(data) {
    closePreview();
    busy = false;
    var raw = (data && data.ids) || [];
    ids = raw.filter(function (id) { return !!META[id]; });
    contextId = (data && data.context_id) || 0;
    var text = (data && data.text) || '';
    textEl.textContent = text;
    emptyEl.hidden = !!text.trim();
    textEl.hidden = !text.trim();
    listEl.innerHTML = '';
    ids.forEach(function (id, i) {
      var meta = META[id];
      var li = document.createElement('li');
      li.className = 'action' + (i === 0 ? ' first' : '');
      var title = document.createElement('span');
      title.className = 'title';
      title.textContent = t(meta.title);
      var hint = document.createElement('span');
      hint.className = 'hint';
      hint.textContent = t(meta.hint);
      li.appendChild(title);
      li.appendChild(hint);
      li.addEventListener('click', function () { run(id); });
      listEl.appendChild(li);
    });
    statusEl.textContent = '';
  }

  function load() {
    invoke('actions_data')
      .then(render)
      .catch(function (e) {
        statusEl.textContent = String(e);
      });
  }

  // 预览态下 Enter：宿主按会话正文重新计算并复制（不信任前端预览文本）
  function copyPreview() {
    if (!previewAction || busy) return;
    busy = true;
    invoke('actions_run', { action: previewAction, context_id: contextId, copy: true })
      .then(function (msg) {
        busy = false;
        statusEl.textContent = msg || t('actions.json.copied');
      })
      .catch(function (e) {
        // 复制失败：保留预览，可再次按 Enter 重试
        busy = false;
        statusEl.textContent = String(e);
      });
  }

  // 打开 JSON 结果预览（不写剪贴板、不外发、不关窗口）
  function openJsonPreview(id) {
    if (busy) return;
    busy = true;
    invoke('actions_run', { action: id, context_id: contextId, copy: false })
      .then(function (out) {
        busy = false;
        showPreview(id, String(out == null ? '' : out));
        statusEl.textContent = '';
      })
      .catch(function (e) {
        busy = false;
        statusEl.textContent = String(e);
      });
  }

  function run(id) {
    if (PREVIEW_ACTIONS[id]) {
      openJsonPreview(id);
      return;
    }
    invoke('actions_run', { action: id, context_id: contextId })
      .then(function (msg) {
        statusEl.textContent = msg || '';
        if (id === 'copy') {
          setTimeout(function () {
            invoke('hide_actions').catch(function () {});
          }, 450);
        } else if (id !== 'paste') {
          invoke('hide_actions').catch(function () {});
        }
      })
      .catch(function (e) {
        statusEl.textContent = String(e);
      });
  }

  document.addEventListener('keydown', function (e) {
    if (previewOpen) {
      if (e.key === 'Escape') {
        // 预览 → 回动作列表（不退出窗口、不释放上下文引用）
        e.preventDefault();
        closePreview();
        statusEl.textContent = '';
        return;
      }
      if (e.key === 'Enter' && !e.ctrlKey) {
        e.preventDefault();
        copyPreview();
        return;
      }
      return;
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      invoke('hide_actions').catch(function () {});
    } else if (e.key === 'Enter' && !e.ctrlKey) {
      e.preventDefault();
      if (ids.length) run(ids[0]);
    }
  });

  document.getElementById('close').addEventListener('click', function () {
    invoke('hide_actions').catch(function () {});
  });

  listen('actions:show', load);
  window.addEventListener('focus', load);
  load();
})();
