// 长截图浮动控制条：覆盖层本身鼠标穿透，这里提供暂停/继续与切换手动滚动两个按钮。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var i18n = window.eftoI18n || {
    t: function (key, fb) { return fb != null ? fb : key; },
    ready: Promise.resolve(),
    apply: function () {}
  };
  function T(key, fb) { return i18n.t(key, fb); }

  var btnPause = document.getElementById('btn-pause');
  var btnManual = document.getElementById('btn-manual');
  var paused = false;

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error('ipc unavailable'));
    }
    return I.invoke(cmd, payload || {});
  }

  function paint(s) {
    if (!s) return;
    paused = s.state === 'paused';
    btnPause.textContent = paused ? T('shot.long.resume') : T('shot.long.pause');
    btnPause.disabled = !s.can_pause;
    btnManual.disabled = !s.can_manual;
  }

  function refresh() {
    invoke('screenshot_long_status')
      .then(function (s) {
        paint(s);
        if (s && s.running) {
          setTimeout(refresh, 300);
        }
      })
      .catch(function () {
        setTimeout(refresh, 600);
      });
  }

  btnPause.addEventListener('click', function () {
    invoke('screenshot_long_pause', { paused: !paused })
      .then(paint)
      .catch(function () {});
  });
  btnManual.addEventListener('click', function () {
    invoke('screenshot_long_manual')
      .then(paint)
      .catch(function () {});
  });

  function start() {
    if (i18n.apply) i18n.apply();
    refresh();
  }
  if (i18n.ready && typeof i18n.ready.then === 'function') {
    i18n.ready.then(start);
  } else {
    start();
  }
})();
