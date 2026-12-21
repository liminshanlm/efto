// efto 主题：所有本地窗口共用一套解析规则。
//
// 在 <head> 里、样式表之前同步加载：先用本地缓存把 html[data-theme] 打上，
// 避免浅色环境下首帧闪一下深色；随后再用 theme_mode 与磁盘设置对齐。
// 模式只有三种：system（跟随系统）/ dark / light。
//
// 外观自定义（强调色 / 搜索框面板不透明度 / 界面缩放）走同一套对齐逻辑：
// 先读 localStorage 缓存避免首帧闪动，再用 appearance_settings 与磁盘对齐。
(function () {
  'use strict';

  var KEY = 'efto.theme';
  var APPEARANCE_KEY = 'efto.appearance';
  var mq = window.matchMedia('(prefers-color-scheme: dark)');
  var mode = localStorage.getItem(KEY) || 'system';
  var appearance = readCachedAppearance();

  // 叠加层页面（截图 / 取色 / 钉图 / 长图控制 / 便签）依赖 innerWidth/innerHeight
  // 与选区坐标一一对应，不做界面缩放，否则坐标会整体偏移。
  var NO_ZOOM_PAGES = {
    'screenshot.html': 1,
    'color-picker.html': 1,
    'pin.html': 1,
    'long-controls.html': 1,
    'note.html': 1
  };

  function pageName() {
    var p = location.pathname;
    return p.slice(p.lastIndexOf('/') + 1) || 'index.html';
  }

  function isMainPanel() {
    return pageName() === 'index.html';
  }

  function readCachedAppearance() {
    try {
      var raw = localStorage.getItem(APPEARANCE_KEY);
      var a = raw ? JSON.parse(raw) : null;
      if (a && typeof a === 'object') {
        return {
          accent_color: typeof a.accent_color === 'string' ? a.accent_color : '',
          panel_opacity: typeof a.panel_opacity === 'number' ? a.panel_opacity : 90,
          ui_scale: typeof a.ui_scale === 'number' ? a.ui_scale : 100
        };
      }
    } catch (e) {}
    return { accent_color: '', panel_opacity: 90, ui_scale: 100 };
  }

  function resolve(m) {
    if (m === 'dark' || m === 'light') return m;
    return mq.matches ? 'dark' : 'light';
  }

  function parseHex(s) {
    if (!/^#[0-9a-fA-F]{6}$/.test(s || '')) return null;
    return [
      parseInt(s.slice(1, 3), 16),
      parseInt(s.slice(3, 5), 16),
      parseInt(s.slice(5, 7), 16)
    ];
  }

  function toHex(c) {
    return '#' + c.map(function (v) {
      return ('0' + v.toString(16)).slice(-2);
    }).join('');
  }

  function mix(c, target, p) {
    return c.map(function (v, i) {
      return Math.round(v + (target[i] - v) * p);
    });
  }

  function rgba(c, a) {
    return 'rgba(' + c[0] + ', ' + c[1] + ', ' + c[2] + ', ' + a + ')';
  }

  // 把外观参数画到当前页面：自定义强调色时覆盖强调色令牌；
  // 只有搜索框主面板是透明窗口，面板不透明度只作用于它；
  // 叠加层页面不缩放。
  function applyAppearance() {
    var root = document.documentElement;
    var light = resolve(mode) === 'light';
    var a = appearance;
    var rgb = parseHex(a.accent_color);
    if (rgb) {
      root.style.setProperty('--accent', toHex(rgb));
      root.style.setProperty('--accent-rgb', rgb.join(', '));
      root.style.setProperty('--accent-strong', toHex(light ? mix(rgb, [0, 0, 0], 0.22) : mix(rgb, [255, 255, 255], 0.25)));
      root.style.setProperty('--accent-hover', toHex(light ? mix(rgb, [0, 0, 0], 0.26) : mix(rgb, [255, 255, 255], 0.32)));
    } else {
      root.style.removeProperty('--accent');
      root.style.removeProperty('--accent-rgb');
      root.style.removeProperty('--accent-strong');
      root.style.removeProperty('--accent-hover');
    }
    if (isMainPanel()) {
      var pct = Math.max(60, Math.min(100, Number(a.panel_opacity) || 90));
      // 与默认值一致时不覆盖，保留浅色主题原有的 0.94 底色
      if (pct === 90) root.style.removeProperty('--bg');
      else root.style.setProperty('--bg', rgba(light ? [250, 251, 254] : [17, 19, 26], pct / 100));
    }
    if (!NO_ZOOM_PAGES[pageName()]) {
      var z = a.ui_scale === 110 || a.ui_scale === 120 ? a.ui_scale / 100 : 1;
      root.style.zoom = z === 1 ? '' : String(z);
    }
  }

  function paint(m) {
    document.documentElement.dataset.theme = resolve(m);
    applyAppearance();
  }

  function set(m) {
    mode = m === 'dark' || m === 'light' ? m : 'system';
    localStorage.setItem(KEY, mode);
    paint(mode);
  }

  function setAppearance(a) {
    if (!a || typeof a !== 'object') return;
    appearance = {
      accent_color: typeof a.accent_color === 'string' ? a.accent_color : '',
      panel_opacity: typeof a.panel_opacity === 'number' ? a.panel_opacity : 90,
      ui_scale: typeof a.ui_scale === 'number' ? a.ui_scale : 100
    };
    try {
      localStorage.setItem(APPEARANCE_KEY, JSON.stringify(appearance));
    } catch (e) {}
    applyAppearance();
  }

  paint(mode);

  // 跟随系统时，Windows 的明暗切换要即时反映到已打开的窗口
  function onSystemChange() {
    if (mode === 'system') paint(mode);
  }
  if (mq.addEventListener) mq.addEventListener('change', onSystemChange);
  else if (mq.addListener) mq.addListener(onSystemChange);

  // 供页面调用：设置页切换主题后立刻重画自己
  window.eftoTheme = {
    current: function () { return mode; },
    set: set,
    applyAppearance: applyAppearance,
    setAppearance: setAppearance
  };

  var I = window.__TAURI_INTERNALS__;
  if (!I || typeof I.invoke !== 'function') return;

  // 本地缓存可能缺失（清过 WebView 数据）或被手改过 settings.json：以磁盘为准
  I.invoke('theme_mode')
    .then(function (m) {
      if (typeof m === 'string') set(m);
    })
    .catch(function () {});

  I.invoke('appearance_settings')
    .then(function (a) {
      if (a && typeof a === 'object') setAppearance(a);
    })
    .catch(function () {});

  // 设置页保存主题后广播给其它已打开的窗口
  function listen(eventName, handler) {
    try {
      var cb = I.transformCallback(handler, false);
      I.invoke('plugin:event|listen', {
        event: eventName,
        target: { kind: 'Any' },
        handler: cb
      }).catch(function () {});
    } catch (e) {
      // 没有事件通道（例如非 Tauri 环境）时只保留本地缓存效果
    }
  }

  listen('settings:theme', function (ev) {
    var p = ev && ev.payload;
    set(typeof p === 'string' ? p : String(p));
  });

  listen('settings:appearance', function (ev) {
    setAppearance(ev && ev.payload);
  });
})();
