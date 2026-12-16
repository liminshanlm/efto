// 钉图窗口：把一张 png 贴在屏幕上。
// 后端通过 initialization_script 注入 window.__EFTO_PIN（钉图 id）。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var i18n = window.eftoI18n || {
    t: function (key, fb) { return fb != null ? fb : key; },
    tf: function (key, vars, fb) { return fb != null ? fb : key; },
    ready: Promise.resolve(),
    apply: function () {}
  };
  function T(key, fb) { return i18n.t(key, fb); }
  function TF(key, vars, fb) { return i18n.tf(key, vars, fb); }
  var id = window.__EFTO_PIN;
  var img = document.getElementById('shot');
  var hint = document.getElementById('hint');
  var hud = document.getElementById('hud');
  var zoom = 1;
  var opacity = 1;
  var hudTimer = null;
  var loadDone = false;

  function clampZoom(z) {
    var v = Math.round(z * 10) / 10;
    if (v < 0.3) v = 0.3;
    if (v > 4) v = 4;
    return Math.round(v * 10) / 10;
  }

  function clampOpacity(o) {
    var v = Math.round(o * 10) / 10;
    if (v < 0.2) v = 0.2;
    if (v > 1) v = 1;
    return Math.round(v * 10) / 10;
  }

  function showHud(text) {
    hud.textContent = text;
    hud.hidden = false;
    clearTimeout(hudTimer);
    hudTimer = setTimeout(function () { hud.hidden = true; }, 900);
  }

  function applyZoom(next, quiet) {
    var z = clampZoom(next);
    zoom = z;
    if (!quiet) showHud(TF('pinw.zoom', { pct: Math.round(zoom * 100) }));
    // 尺寸同步由宿主做（WebView2 前端改不了宿主窗口尺寸）；窗口已关闭时静默忽略
    invoke('pin_zoom', { id: id, scale: zoom }).catch(function () {});
  }

  function applyOpacity(next, quiet) {
    opacity = clampOpacity(next);
    document.documentElement.style.opacity = String(opacity);
    if (!quiet) showHud(TF('pinw.opacity', { pct: Math.round(opacity * 100) }));
  }

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error(T('pinw.err.ipc')));
    }
    return I.invoke(cmd, payload || {});
  }

  function close() {
    invoke('pin_close', { id: id }).catch(function () {});
  }

  function showHint(text) {
    hint.textContent = text;
    hint.hidden = false;
    hint.style.display = 'block';
  }

  if (i18n.ready && i18n.ready.then) {
    i18n.ready.then(function () {
      if (i18n.apply) i18n.apply(document);
      hint.textContent = T('pinw.loading');
      if (!loadDone) hint.hidden = false;
    });
  }

  if (!id) {
    if (i18n.ready && i18n.ready.then) {
      i18n.ready.then(function () {
        if (i18n.apply) i18n.apply(document);
        showHint(T('pinw.err.noId'));
      });
    } else {
      showHint(T('pinw.err.noId'));
    }
    return;
  }

  invoke('pin_load', { id: id })
    .then(function (url) {
      img.src = url;
      loadDone = true;
      hint.style.display = 'none';
    })
    .catch(function (e) {
      loadDone = true;
      if (i18n.ready && i18n.ready.then) {
        i18n.ready.then(function () { showHint(TF('pinw.err.loadFailed', { err: e })); });
      } else {
        showHint(TF('pinw.err.loadFailed', { err: e }));
      }
    });

  // 拖动窗口（整窗拖拽，和 Snipaste 的默认手感一致）
  document.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    invoke('pin_drag', { id: id }).catch(function () {});
  });

  document.addEventListener('dblclick', close);
  document.addEventListener('contextmenu', function (e) {
    e.preventDefault();
    close();
  });

  // 滚轮缩放；Ctrl+滚轮调透明度的施加于根元素，让底下的真实界面透出来
  document.addEventListener('wheel', function (e) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      applyOpacity(opacity + (e.deltaY < 0 ? 0.1 : -0.1));
    } else {
      applyZoom(zoom + (e.deltaY < 0 ? 0.1 : -0.1));
    }
  }, { passive: false });

  document.addEventListener('keydown', function (e) {
    var ctrl = e.ctrlKey || e.metaKey;
    if (e.key === 'Escape') {
      close();
    } else if (ctrl && (e.key === 'c' || e.key === 'C')) {
      e.preventDefault();
      invoke('pin_copy', { id: id }).catch(function () {});
    } else if (ctrl && e.key === 'ArrowUp') {
      e.preventDefault();
      applyOpacity(opacity + 0.1);
    } else if (ctrl && e.key === 'ArrowDown') {
      e.preventDefault();
      applyOpacity(opacity - 0.1);
    } else if (e.key === '+' || e.key === '=') {
      e.preventDefault();
      applyZoom(zoom + 0.1);
    } else if (e.key === '-') {
      e.preventDefault();
      applyZoom(zoom - 0.1);
    } else if (e.key === '0') {
      e.preventDefault();
      applyZoom(1);
    }
  });
})();
