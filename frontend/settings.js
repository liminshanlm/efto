// efto 设置窗口。无打包器，IPC 直接走 Tauri 注入的 __TAURI_INTERNALS__。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error('Tauri IPC 未就绪'));
    }
    return I.invoke(cmd, payload || {});
  }

  function $(id) { return document.getElementById(id); }

  // i18n.js 缺失时退化为"用中文兜底"，设置页仍可操作
  var i18n = window.eftoI18n || {
    t: function (k, fb) { return fb != null ? fb : k; },
    tf: function (k, vars, fb) { return fb != null ? fb : k; },
    ready: Promise.resolve(null)
  };
  function T(key, fallback) { return i18n.t(key, fallback); }
  function TF(key, vars, fallback) { return i18n.tf(key, vars, fallback); }

  function esc(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  var toastTimer = null;
  function toast(text, isError) {
    var el = $('toast');
    el.textContent = text;
    el.hidden = false;
    el.className = 'toast' + (isError ? ' error' : '');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { el.hidden = true; }, 2600);
  }

  // ---------- 导航 ----------
  var wfPendingNavBtn = null;
  function switchPage(btn) {
    document.querySelectorAll('.nav-item').forEach(function (b) {
      b.classList.toggle('active', b === btn);
    });
    var page = btn.dataset.page;
    document.querySelectorAll('.page').forEach(function (p) {
      p.hidden = p.id !== 'page-' + page;
    });
    document.querySelector('.main').scrollTop = 0;
    if (page === 'plugins') loadPlugins();
    if (page === 'runtime') loadRuntime();
    if (page === 'snippets') loadSnippets();
    if (page === 'workflows') loadWorkflows();
  }
  document.querySelectorAll('.nav-item').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var prevPage = document.querySelector('.nav-item.active');
      var prev = prevPage ? prevPage.dataset.page : '';
      var next = btn.dataset.page;
      // 工作流草稿未保存时切页先提示：留在本页或放弃修改后切换
      if (prev === 'workflows' && next !== 'workflows' && typeof window.wfIsDirty === 'function' && window.wfIsDirty()) {
        wfPendingNavBtn = btn;
        var leave = $('wfLeaveGroup');
        if (leave) leave.hidden = false;
        return;
      }
      switchPage(btn);
    });
  });
  var wfLeaveDiscard = $('wfLeaveDiscard');
  if (wfLeaveDiscard) {
    wfLeaveDiscard.addEventListener('click', function () {
      var leave = $('wfLeaveGroup');
      if (leave) leave.hidden = true;
      if (typeof window.wfDiscardDraft === 'function') window.wfDiscardDraft();
      if (wfPendingNavBtn) {
        var btn = wfPendingNavBtn;
        wfPendingNavBtn = null;
        switchPage(btn);
      }
    });
  }
  var wfLeaveStay = $('wfLeaveStay');
  if (wfLeaveStay) {
    wfLeaveStay.addEventListener('click', function () {
      var leave = $('wfLeaveGroup');
      if (leave) leave.hidden = true;
      wfPendingNavBtn = null;
    });
  }

  /// 主窗口的"片段"内置动作会发 `settings:page`，直接切到对应页。
  function listen(name, handler) {
    if (!I || !I.transformCallback) return;
    var cb = I.transformCallback(function (ev) {
      handler(ev && ev.payload);
    }, false);
    invoke('plugin:event|listen', {
      event: name,
      target: { kind: 'Any' },
      handler: cb
    });
  }

  listen('settings:page', function (page) {
    if (typeof page !== 'string') return;
    var btn = document.querySelector('.nav-item[data-page="' + page + '"]');
    if (btn) btn.click();
  });

  // 工作流插件空状态会广播 settings:page 请求打开设置的工作流页：
  // 设置窗口可能是隐藏的，先调用 open_settings 显示并聚焦，再切页。
  listen('plugin:broadcast', function (payload) {
    if (!payload || payload.channel !== 'settings:page') return;
    var page = payload.data;
    if (page !== 'workflows') return;
    invoke('open_settings').catch(function () {});
    var btn = document.querySelector('.nav-item[data-page="workflows"]');
    if (btn) btn.click();
  });

  // ---------- 常规设置 ----------
  var indexDirs = [];
  var savedExtraDirs = '[]';
  var BUILTIN_TOOLS = {
    screenshot: true,
    clipboard: true,
    lock_screen: true,
    tile_windows: true,
    shortcut_guide: true,
    snippets: true,
    file_buffer: true,
    color_picker: true,
    sticky_note: true,
    system_status: true
  };
  var BUILTIN_ORDER = [
    'screenshot',
    'clipboard',
    'lock_screen',
    'tile_windows',
    'shortcut_guide',
    'snippets',
    'file_buffer',
    'color_picker',
    'sticky_note',
    'system_status'
  ];
  // 上一次读到的完整工具列表：保存时据此保留 app:/plugin: 条目与用户顺序
  var savedTools = [];
  // 面板顺序（拖动排序的结果）：只含"已勾选的内置工具 + 全部 app:/plugin: 条目"，
  // 保存时按这个数组原样写回 settings.tools。
  var toolOrder = [];

  // 平台适配信息（宿主 platform_info 下发）：工具/Shell/功能入口都按它展示，
  // 前端不自己猜平台。key = 工具 id，value = 该工具关联的输入控件 id。
  var platformCaps = null;
  var TOOL_INPUTS = {
    screenshot: ['toolScreenshot', 'hkScreenshot'],
    clipboard: ['toolClipboard', 'hkClipboard'],
    lock_screen: ['toolLockScreen', 'hkLockScreen'],
    tile_windows: ['toolTileWindows', 'hkTileWindows'],
    shortcut_guide: ['toolShortcutGuide', 'hkShortcutGuide'],
    snippets: ['toolSnippets', 'hkSnippets'],
    file_buffer: ['toolFileBuffer', 'hkFileBuffer'],
    color_picker: ['toolColorPicker', 'hkColorPicker'],
    sticky_note: ['toolStickyNote', 'hkStickyNote'],
    system_status: ['toolSystemStatus', 'hkSystemStatus']
  };

  function applyPlatformCaps(info) {
    platformCaps = info || {};
    if ($('officialUpdateGroup')) $('officialUpdateGroup').hidden = !(platformCaps.official_update && platformCaps.official_update.supported);
    if (window.eftoOfficialUpdate) window.eftoOfficialUpdate.caps = platformCaps.official_update || { supported: false, notes: [] };
    var version = $('aboutVersion');
    if (version && platformCaps.version) version.textContent = platformCaps.version;
    var tools = platformCaps.tools || [];
    Object.keys(TOOL_INPUTS).forEach(function (id) {
      if (tools.indexOf(id) >= 0) return;
      TOOL_INPUTS[id].forEach(function (inputId) {
        var el = $(inputId);
        if (el && el.closest('.row')) el.closest('.row').hidden = true;
      });
    });
    if (!platformCaps.features || !platformCaps.features.universal_actions) {
      var ua = $('uaEnabled');
      if (ua && ua.closest('.row')) ua.closest('.row').hidden = true;
    }
    // 开机启动只有 Windows 有实现（HKCU Run）；其它平台整行不渲染，避免点了必然失败
    var autoRow = $('autostartRow');
    if (autoRow) {
      autoRow.hidden = !(platformCaps.features && platformCaps.features.autostart);
      if (!autoRow.hidden) loadAutostart();
    }
    var shells = platformCaps.shells || [];
    var sel = $('commandShell');
    if (sel) {
      Array.prototype.forEach.call(sel.options, function (opt) {
        opt.hidden = shells.length > 0 && shells.indexOf(opt.value) < 0;
      });
    }
    // WSL 发行版只有 wsl 可用时才有意义
    var wsl = $('commandWslDistro');
    if (wsl && wsl.closest('.row')) {
      wsl.closest('.row').hidden = shells.indexOf('wsl') < 0;
    }
    // 终端模式非 Windows 未实现（明确报错），入口不展示
    if (!platformCaps.features || !platformCaps.features.terminal_mode) {
      var term = document.querySelector('#commandModeSeg .seg-item[data-mode="terminal"]');
      if (term) term.hidden = true;
    }
    paintRuntimeCopy();
  }

  // 运行时安装引导与占位符按平台换一套 key：macOS 走 Homebrew / python3，
  // 没有 Windows 安装包的「Add to PATH」环节，路径前缀也不同。
  // 换的是 data-i18n* 属性，切语言时 apply() 仍按属性重画，不会退回 Windows 文案。
  function paintRuntimeCopy() {
    if (!platformCaps || platformCaps.platform !== 'macos') return;
    var swaps = [
      ['nodePath', 'placeholder', 'settings.runtime.node.placeholderMac'],
      ['pythonPath', 'placeholder', 'settings.runtime.python.placeholderMac'],
      ['nodeGuide', 'i18n', 'settings.runtime.node.guideMac'],
      ['pythonGuide', 'i18n', 'settings.runtime.python.guideMac']
    ];
    swaps.forEach(function (s) {
      var el = $(s[0]);
      if (!el) return;
      if (s[1] === 'placeholder') {
        el.setAttribute('data-i18n-placeholder', s[2]);
      } else {
        var span = el.querySelector('[data-i18n]');
        if (span) span.setAttribute('data-i18n', s[2]);
      }
    });
    if (window.eftoI18n && window.eftoI18n.apply) window.eftoI18n.apply(document);
  }

  // 权限区块：仅 macOS 展示（Windows 无此授权模型）
  function loadPermissions() {
    if (!platformCaps || platformCaps.platform !== 'macos') return;
    $('permGroup').hidden = false;
    invoke('permission_status')
      .then(function (p) {
        var paint = function (id, on) {
          var el = $(id);
          el.textContent = T(on ? 'settings.perm.granted' : 'settings.perm.notGranted');
          el.className = 'hint ' + (on ? 'ok' : 'error');
        };
        paint('permA11yState', !!p.accessibility);
        paint('permScreenState', !!p.screen_recording);
      })
      .catch(function (e) {
        console.warn('[settings] 权限状态读取失败: ' + e);
      });
  }

  function paintTheme(mode) {
    document.querySelectorAll('#themeSeg .seg-item').forEach(function (btn) {
      var on = btn.dataset.theme === mode;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }

  function paintAppearanceScale(scale) {
    document.querySelectorAll('#appearanceScaleSeg .seg-item').forEach(function (btn) {
      var on = Number(btn.dataset.scale) === Number(scale);
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }

  function appearanceValue() {
    var scaleBtn = document.querySelector('#appearanceScaleSeg .seg-item.active');
    return {
      accent_color: $('appearanceAccent').value.trim(),
      panel_opacity: Number($('appearanceOpacity').value) || 90,
      ui_scale: Number(scaleBtn ? scaleBtn.dataset.scale : 100) || 100
    };
  }

  function paintAppearance(a) {
    a = a || {};
    $('appearanceAccent').value = a.accent_color || '';
    $('appearanceOpacity').value = a.panel_opacity || 90;
    $('appearanceOpacityValue').textContent = ($('appearanceOpacity').value || 90) + '%';
    paintAppearanceScale(a.ui_scale || 100);
  }

  // 外观即时生效：先重画当前窗口，再落盘（后端会把同一个对象广播给其它窗口）
  function applyAppearance() {
    var a = appearanceValue();
    if (window.eftoTheme && window.eftoTheme.setAppearance) window.eftoTheme.setAppearance(a);
    invoke('set_settings', { patch: { appearance: a } }).catch(function (e) {
      toast(T('settings.toast.saveThemeFailed', '保存主题失败：') + e, true);
    });
  }

  function paintCommandMode(mode) {
    document.querySelectorAll('#commandModeSeg .seg-item').forEach(function (btn) {
      var on = btn.dataset.mode === mode;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }

  function commandModeValue() {
    var btn = document.querySelector('#commandModeSeg .seg-item.active');
    return btn ? btn.dataset.mode : 'inline';
  }

  function paintShotFormat(fmt) {
    document.querySelectorAll('#shotFormatSeg .seg-item').forEach(function (btn) {
      var on = btn.dataset.format === fmt;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    });
    var row = $('shotQualityRow');
    if (row) row.hidden = fmt !== 'jpeg';
  }

  function shotFormatValue() {
    var btn = document.querySelector('#shotFormatSeg .seg-item.active');
    return btn ? btn.dataset.format : 'png';
  }

  function shotQualityValue() {
    var q = Number($('shotQuality').value);
    return isFinite(q) && $('shotQuality').value !== '' ? q : 90;
  }

  function paintShotDetect(mode) {
    document.querySelectorAll('#shotDetectSeg .seg-item').forEach(function (btn) {
      var on = btn.dataset.detect === mode;
      btn.classList.toggle('active', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }

  function shotDetectValue() {
    var btn = document.querySelector('#shotDetectSeg .seg-item.active');
    return btn ? btn.dataset.detect : 'window';
  }

  // 主题即时生效：先重画当前窗口，再落盘（后端会把其它窗口的原生标题栏一起切过来）
  function chooseTheme(mode) {
    if (window.eftoTheme) window.eftoTheme.set(mode);
    paintTheme(mode);
    invoke('set_settings', { patch: { theme: mode } }).catch(function (e) {
      toast(T('settings.toast.saveThemeFailed', '保存主题失败：') + e, true);
    });
  }

  function renderSettings(s) {
    paintTheme(s.theme || 'system');
    paintAppearance(s.appearance);
    $('languageSelect').value = s.language || 'auto';
    $('hotkey').value = s.hotkey || '';
    $('maxResults').value = s.max_results;
    $('refreshInterval').value = s.refresh_interval_secs;
    $('hideOnBlur').checked = !!s.hide_on_blur;
    $('alwaysOnTop').checked = !!s.always_on_top;
    $('perfProbe').checked = !!s.perf_probe_enabled;
    $('queryLearning').checked = !!s.query_learning_enabled;
    $('monitorPlacement').value = s.monitor_placement || 'current';
    $('fixedMonitor').value = (s.fixed_monitor == null) ? 0 : s.fixed_monitor;
    $('restoreFocusOnCancel').checked = s.restore_focus_on_cancel !== false;
    $('enableRegistry').checked = !!s.enable_registry;
    $('enableDirScan').checked = !!s.enable_dir_scan;
    $('enableBookmarks').checked = !!s.enable_bookmarks;
    indexDirs = (s.extra_dirs || []).slice();
    savedExtraDirs = JSON.stringify(indexDirs);
    renderIndexDirs();
    var tools = s.tools || [];
    savedTools = tools.slice();
    $('toolScreenshot').checked = tools.indexOf('screenshot') >= 0;
    $('toolClipboard').checked = tools.indexOf('clipboard') >= 0;
    $('toolLockScreen').checked = tools.indexOf('lock_screen') >= 0;
    $('toolTileWindows').checked = tools.indexOf('tile_windows') >= 0;
    $('toolShortcutGuide').checked = tools.indexOf('shortcut_guide') >= 0;
    $('toolSnippets').checked = tools.indexOf('snippets') >= 0;
    $('toolFileBuffer').checked = tools.indexOf('file_buffer') >= 0;
    $('toolColorPicker').checked = tools.indexOf('color_picker') >= 0;
    $('toolStickyNote').checked = tools.indexOf('sticky_note') >= 0;
    $('toolSystemStatus').checked = tools.indexOf('system_status') >= 0;
    // 顺序列表必须在勾选框赋值之后算：reconcileToolOrder 依据勾选状态取舍，
    // 先算会把"还没勾上"的内置工具全删掉（实测只剩 app: 条目）。
    toolOrder = tools.slice();
    reconcileToolOrder();
    renderToolOrder();
    $('uaEnabled').checked = s.universal_actions_enabled !== false;
    $('uaHotkey').value = s.universal_actions_hotkey || 'Ctrl+Alt+Space';
    $('stHotkey').value = s.selection_translate_hotkey || '';
    engines = (s.web_searches || []).slice();
    renderEngines();
    renderEngineSelect(s.web_search_engine || '');
    $('webSearchFallback').checked = s.web_search_fallback !== false;
    var hotkeys = s.tool_hotkeys || {};
    $('hkScreenshot').value = hotkeys.screenshot || '';
    $('hkClipboard').value = hotkeys.clipboard || '';
    $('hkLockScreen').value = hotkeys.lock_screen || '';
    $('hkTileWindows').value = hotkeys.tile_windows || '';
    $('hkShortcutGuide').value = hotkeys.shortcut_guide || '';
    $('hkSnippets').value = hotkeys.snippets || '';
    $('hkFileBuffer').value = hotkeys.file_buffer || '';
    $('nodePath').value = s.node_path || '';
    $('pythonPath').value = s.python_path || '';
    $('commandEnabled').checked = s.command_enabled !== false;
    $('commandPrefix').value = s.command_prefix || '>';
    $('commandShell').value =
      s.command_shell || (platformCaps && platformCaps.default_shell) || 'powershell';
    $('commandShellPath').value = s.command_shell_path || '';
    $('commandWslDistro').value = s.command_wsl_distro || '';
    $('commandCustomArgs').value = s.command_custom_args || '';
    $('commandTimeout').value = s.command_timeout_secs || 10;
    paintCommandMode(s.command_run_mode || 'inline');
    $('shotDir').value = s.shot_dir || '';
    paintShotFormat(s.shot_format || 'png');
    $('shotQuality').value = s.shot_jpeg_quality != null ? s.shot_jpeg_quality : 90;
    $('shotNameTemplate').value = s.shot_name_template || '';
    $('shotLongNameTemplate').value = s.shot_long_name_template || '';
    $('shotAlsoSave').checked = !!s.shot_also_save_on_copy;
    paintShotDetect(s.shot_detect_mode || 'window');
    renderModels(s);
  }

  function dirKey(p) {
    return String(p || '').replace(/[\\/]+$/, '').toLowerCase();
  }

  // ---------- 开机启动 ----------
  // 事实来源是注册表（HKCU Run），不经过 settings.json：这里不读 s.*，也不参与
  // 「保存」按钮。拨动即写/删，失败把开关拨回去再 toast，不静默成功。
  var autostartBusy = false;

  function paintAutostart(st) {
    var box = $('autostart');
    var desc = $('autostartDesc');
    if (!box) return;
    box.checked = !!(st && st.enabled);
    if (desc) {
      desc.className = 'desc';
      // 值指向别的 exe：如实说明，下次启动会自动校准，不用用户手动重拨
      if (st && st.stale) {
        desc.textContent = T('settings.autostart.stale', '已开启但指向旧位置，下次启动会自动校正为当前程序');
      } else {
        desc.textContent = T('settings.autostart.desc', '登录后自动运行 efto，热键开机即可用；下次登录生效');
      }
    }
  }

  function loadAutostart() {
    invoke('autostart_status')
      .then(paintAutostart)
      .catch(function (e) {
        // 读不到注册表时停在"未勾选"，并把原因写在说明行，不给假状态
        var box = $('autostart');
        if (box) box.checked = false;
        var desc = $('autostartDesc');
        if (desc) {
          desc.className = 'desc error';
          desc.textContent = T('settings.autostart.readFailed', '读取开机启动状态失败：') + e;
        }
      });
  }

  function toggleAutostart() {
    var box = $('autostart');
    if (!box || autostartBusy) return;
    var want = box.checked;
    autostartBusy = true;
    box.disabled = true;
    invoke('set_autostart', { enabled: want })
      .then(paintAutostart)
      .catch(function (e) {
        // 失败回滚到拨动前的状态
        box.checked = !want;
        toast(
          (want
            ? T('settings.autostart.enableFailed', '开启开机启动失败：')
            : T('settings.autostart.disableFailed', '关闭开机启动失败：')) + e,
          true
        );
      })
      .then(function () {
        autostartBusy = false;
        box.disabled = false;
      });
  }

  // ---------- 常用工具：面板顺序（拖动排序） ----------
  // 内置工具的中文名（顺序列表要显示可读名字；勾选框那侧用的是静态 HTML 文案）
  var TOOL_LABELS = {
    screenshot: ['settings.tool.screenshot.label', '截图'],
    clipboard: ['settings.tool.clipboard.label', '剪贴板'],
    lock_screen: ['settings.tool.lock.label', '锁屏'],
    tile_windows: ['settings.tool.tile.label', '操作窗口'],
    shortcut_guide: ['settings.tool.shortcut.label', '快捷键指南'],
    snippets: ['settings.tool.snippets.label', '片段'],
    file_buffer: ['settings.tool.fileBuffer.label', '文件缓冲'],
    color_picker: ['settings.tool.colorPicker.label', '颜色提取器'],
    sticky_note: ['settings.tool.stickyNote.label', '便签纸'],
    system_status: ['settings.tool.systemStatus.label', '系统状态']
  };

  /// 把 toolOrder 对齐到"当前勾选状态"：去掉未勾选的内置工具，
  /// 把新勾选但还不在列表里的内置工具按 BUILTIN_ORDER 追加到末尾。
  /// app:/plugin: 条目原样保留（它们的增删不在这里做）。
  function reconcileToolOrder() {
    var kept = toolOrder.filter(function (t) {
      if (BUILTIN_TOOLS[t]) return toolCheckbox(t) && toolCheckbox(t).checked;
      return true;
    });
    BUILTIN_ORDER.forEach(function (t) {
      var box = toolCheckbox(t);
      if (box && box.checked && kept.indexOf(t) < 0) kept.push(t);
    });
    toolOrder = kept;
  }

  /// 保存前的对齐：以拖动结果 `order` 为准，但把"设置页打开期间主面板新加的
  /// app:/plugin: 条目"追加到末尾（不静默丢弃）。未勾选的内置工具已被
  /// reconcileToolOrder 摘掉，这里再过滤一次防勾选框被改动后未同步。
  function reconcileOrderAgainstFresh(order, fresh) {
    var out = order.filter(function (t) {
      if (BUILTIN_TOOLS[t]) {
        var box = toolCheckbox(t);
        return !!box && box.checked;
      }
      return true;
    });
    fresh.forEach(function (t) {
      if (BUILTIN_TOOLS[t]) return; // 内置工具的顺序与取舍由 toolOrder 决定
      if (out.indexOf(t) < 0) out.push(t);
    });
    return out;
  }

  function toolCheckbox(id) {
    var boxId = TOOL_INPUTS[id] && TOOL_INPUTS[id][0];
    return boxId ? $(boxId) : null;
  }

  function toolDisplayName(id) {
    if (BUILTIN_TOOLS[id]) {
      var l = TOOL_LABELS[id];
      return l ? T(l[0], l[1]) : id;
    }
    if (id.indexOf('app:') === 0) return id.slice(4);
    if (id.indexOf('plugin:') === 0) return id.slice(7);
    return id;
  }

  function toolKindTag(id) {
    if (BUILTIN_TOOLS[id]) return T('settings.tools.kind.builtin', '内置');
    if (id.indexOf('app:') === 0) return T('settings.tools.kind.app', '应用');
    return T('settings.tools.kind.plugin', '插件');
  }

  // 渲染顺序列表。空列表时给一句提示，避免看起来像"坏了"。
  function renderToolOrder() {
    var box = $('toolOrderList');
    if (!box) return;
    if (!toolOrder.length) {
      box.innerHTML = '';
      var empty = document.createElement('div');
      empty.className = 'tool-order-empty';
      empty.textContent = T('settings.tools.order.empty', '还没有加入任何常用工具');
      box.appendChild(empty);
      return;
    }
    box.innerHTML = '';
    toolOrder.forEach(function (id, i) {
      var row = document.createElement('div');
      row.className = 'tool-order-item';
      row.dataset.tool = id;
      row.draggable = false;

      var grip = document.createElement('span');
      grip.className = 'tool-grip';
      grip.textContent = '⠿';
      grip.title = T('settings.tools.order.drag', '拖动调整顺序');
      row.appendChild(grip);

      var no = document.createElement('span');
      no.className = 'tool-order-no';
      no.textContent = String(i + 1);
      row.appendChild(no);

      var name = document.createElement('span');
      name.className = 'tool-order-name';
      name.textContent = toolDisplayName(id);
      row.appendChild(name);

      var tag = document.createElement('span');
      tag.className = 'dir-tag';
      tag.textContent = toolKindTag(id);
      row.appendChild(tag);

      // app:/plugin: 条目给一个移除入口（内置工具的增删走上面的勾选框）
      if (!BUILTIN_TOOLS[id]) {
        var rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'btn ghost dir-remove';
        rm.textContent = T('settings.tools.order.remove', '移除');
        rm.addEventListener('click', function () {
          toolOrder = toolOrder.filter(function (x) { return x !== id; });
          savedTools = savedTools.filter(function (x) { return x !== id; });
          renderToolOrder();
          markToolsDirty();
        });
        row.appendChild(rm);
      }

      attachDragHandlers(row, grip);
      box.appendChild(row);
    });
  }

  /// 指针拖动排序：WKWebView 里 HTML5 dnd 的 dragover 不稳，这里用 pointer 事件。
  /// 拖动中只在"越过相邻项中线"时交换 DOM 位置，松手后按 DOM 顺序回写 toolOrder。
  function attachDragHandlers(row, grip) {
    grip.addEventListener('pointerdown', function (down) {
      down.preventDefault();
      var list = row.parentNode;
      if (!list) return;
      grip.setPointerCapture(down.pointerId);
      row.classList.add('dragging');
      var prevY = down.clientY;

      function onMove(e) {
        var items = Array.prototype.slice.call(list.querySelectorAll('.tool-order-item'));
        var cy = e.clientY;
        var goingDown = cy > prevY;
        prevY = cy;
        // 找与当前拖动项最近的兄弟，比较中线决定是否换位
        for (var i = 0; i < items.length; i++) {
          var other = items[i];
          if (other === row) continue;
          var r = other.getBoundingClientRect();
          var mid = r.top + r.height / 2;
          if (goingDown && cy > mid && row.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING) {
            list.insertBefore(row, other.nextSibling);
            break;
          }
          if (!goingDown && cy < mid && row.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_PRECEDING) {
            list.insertBefore(row, other);
            break;
          }
        }
      }

      function onUp() {
        grip.removeEventListener('pointermove', onMove);
        grip.removeEventListener('pointerup', onUp);
        grip.removeEventListener('pointercancel', onUp);
        row.classList.remove('dragging');
        // 用 DOM 顺序回写（拖动只改视觉顺序，数据以此为准）
        var order = Array.prototype.slice
          .call(list.querySelectorAll('.tool-order-item'))
          .map(function (el) { return el.dataset.tool; });
        toolOrder = order;
        renderToolOrder();
        markToolsDirty();
      }

      grip.addEventListener('pointermove', onMove);
      grip.addEventListener('pointerup', onUp);
      grip.addEventListener('pointercancel', onUp);
    });
  }

  // 顺序/成员变了就提示"未保存"，与勾选框的提示保持一致
  function markToolsDirty() {
    var hint = $('toolsDirtyHint');
    if (!hint) return;
    hint.hidden = false;
    hint.textContent = T('settings.tools.order.dirty', '顺序已调整，点“保存设置”生效');
  }

  function renderIndexDirs() {
    var box = $('indexDirList');
    if (!indexDirs.length) {
      box.innerHTML = '';
      return;
    }
    box.innerHTML = indexDirs.map(function (d, i) {
      return '<div class="dir-item">' +
        '<span class="dir-path mono" title="' + esc(d) + '">' + esc(d) + '</span>' +
        '<button class="btn ghost dir-remove" data-i="' + i + '">' + esc(T('settings.index.removeDir', '移除')) + '</button>' +
        '</div>';
    }).join('');
  }

  function addIndexDir() {
    invoke('pick_index_dir')
      .then(function (path) {
        if (!path) return;
        var key = dirKey(path);
        var dup = indexDirs.some(function (d) { return dirKey(d) === key; });
        if (dup) {
          toast(T('settings.toast.dirExists', '该目录已在列表里'));
          return;
        }
        indexDirs.push(path);
        renderIndexDirs();
      })
      .catch(function (e) { toast(T('settings.toast.pickFailed', '打开选择框失败：') + e, true); });
  }

  function loadSettings() {
    invoke('get_settings')
      .then(function (s) { renderSettings(s); refreshQueryLearningStatus(); })
      .catch(function (e) { toast(T('settings.toast.loadFailed', '读取设置失败：') + e, true); });
  }

  // 本地查询习惯规模：只在设置页展示，不泄露词或应用。
  function refreshQueryLearningStatus() {
    var el = $('queryLearningDesc');
    if (!el) return;
    invoke('query_learning_status')
      .then(function (st) {
        if (!st) return;
        el.textContent = TF('settings.learning.words', { n: st.words || 0 },
          '已记录 ' + (st.words || 0) + ' 个词；清空后恢复基础排序');
      })
      .catch(function () {});
  }

  function saveSettings() {
    var hint = document.querySelector('.page:not([hidden]) .footer-actions .hint') || $('saveHint');
    var dirsChanged = JSON.stringify(indexDirs) !== savedExtraDirs;
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    // 工具顺序即面板顺序与 Alt+编号：以拖动后的 toolOrder 为准。
    // 重新读一次设置，避免覆盖主面板在设置页打开期间新加的 app:/plugin: 条目：
    // 它们不在 toolOrder 里时追加到末尾（用户没拖过就不该丢）。
    invoke('get_settings')
      .then(function (cur) {
        var fresh = (cur && cur.tools) || savedTools;
        var tools = reconcileOrderAgainstFresh(toolOrder, fresh);
        var patch = {
          hotkey: $('hotkey').value.trim(),
          max_results: Number($('maxResults').value) || 12,
          refresh_interval_secs: Number($('refreshInterval').value) || 0,
          hide_on_blur: $('hideOnBlur').checked,
          always_on_top: $('alwaysOnTop').checked,
          monitor_placement: $('monitorPlacement').value,
          fixed_monitor: Number($('fixedMonitor').value) || 0,
          restore_focus_on_cancel: $('restoreFocusOnCancel').checked,
          enable_registry: $('enableRegistry').checked,
          enable_dir_scan: $('enableDirScan').checked,
          enable_bookmarks: $('enableBookmarks').checked,
          extra_dirs: indexDirs,
          tools: tools,
          command_enabled: $('commandEnabled').checked,
          command_prefix: $('commandPrefix').value.trim(),
          command_shell: $('commandShell').value,
          command_shell_path: $('commandShellPath').value.trim(),
          command_wsl_distro: $('commandWslDistro').value.trim(),
          command_custom_args: $('commandCustomArgs').value.trim(),
          command_timeout_secs: Number($('commandTimeout').value) || 10,
          command_run_mode: commandModeValue(),
          universal_actions_enabled: $('uaEnabled').checked,
          universal_actions_hotkey: $('uaHotkey').value.trim(),
          selection_translate_hotkey: $('stHotkey').value.trim(),
          shot_dir: $('shotDir').value.trim(),
          shot_format: shotFormatValue(),
          shot_jpeg_quality: shotQualityValue(),
          shot_name_template: $('shotNameTemplate').value.trim(),
          shot_long_name_template: $('shotLongNameTemplate').value.trim(),
          shot_also_save_on_copy: $('shotAlsoSave').checked,
          shot_detect_mode: shotDetectValue(),
          perf_probe_enabled: $('perfProbe').checked,
          query_learning_enabled: $('queryLearning').checked,
          appearance: appearanceValue()
        };
        return invoke('set_settings', { patch: patch });
      })
      .then(function () {
        hint.className = 'hint ok';
        if (!dirsChanged) {
          hint.textContent = T('settings.common.saved', '已保存');
          setTimeout(function () { hint.textContent = ''; }, 2200);
          return;
        }
        savedExtraDirs = JSON.stringify(indexDirs);
        hint.textContent = T('settings.index.savedReindexing', '已保存，正在重建索引…');
        return invoke('refresh_index').then(function () {
          hint.textContent = T('settings.index.savedReindexed', '已保存，索引已重建');
          setTimeout(function () { hint.textContent = ''; }, 2200);
          loadIndex();
        });
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  // ---------- 索引 ----------
  function loadIndex() {
    invoke('index_status')
      .then(function (st) {
        var r = st.report || {};
        $('indexCount').textContent = TF('settings.index.counts', {
          apps: st.apps || 0,
          plugins: st.plugins || 0
        }, (st.apps || 0) + ' 应用 / ' + (st.plugins || 0) + ' 插件');
        $('indexMeta').textContent = r.elapsed_ms
          ? TF('settings.index.lastElapsed', { ms: r.elapsed_ms }, '上次重建耗时 ' + r.elapsed_ms + ' ms')
          : T('settings.index.never', '尚未重建');
        $('indexSources').textContent = TF('settings.index.sources', {
          start: r.start_menu || 0,
          desktop: r.desktop || 0,
          registry: r.registry || 0,
          dir: r.dir_scan || 0,
          system: r.system || 0,
          dup: r.dropped_duplicates || 0
        }, '开始菜单 ' + (r.start_menu || 0) + ' · 桌面 ' + (r.desktop || 0) +
          ' · 注册表 ' + (r.registry || 0) + ' · 目录 ' + (r.dir_scan || 0) +
          ' · 系统 ' + (r.system || 0) + ' · 去重 ' + (r.dropped_duplicates || 0));
        var w = st.watch || {};
        var desc = $('indexWatchDesc');
        if (desc) {
          if (w.watching) {
            desc.textContent = T('settings.index.watch.on',
              '变更监听运行中：开始菜单与已索引目录变动后自动增量更新');
          } else if (w.last_error) {
            desc.textContent = TF('settings.index.watch.fallback', { err: w.last_error },
              '变更监听未运行，已回退定时策略：' + w.last_error);
          } else {
            desc.textContent = T('settings.index.watch.idle',
              '变更监听尚未启动；监听不可用时回退到上面的定时策略');
          }
        }
      })
      .catch(function (e) { toast(T('settings.index.loadFailed', '读取索引状态失败：') + e, true); });
  }

  function reindex() {
    var btn = $('reindex');
    btn.disabled = true;
    btn.textContent = T('settings.index.rebuilding', '重建中…');
    invoke('refresh_index')
      .then(function (r) {
        toast((r && r.merged != null)
          ? TF('settings.index.rebuilt', { n: r.merged }, '索引已重建：' + r.merged + ' 条')
          : T('settings.index.rebuiltDone', '完成'));
        loadIndex();
        loadPlugins();
      })
      .catch(function (e) { toast(T('settings.index.rebuildFailed', '重建失败：') + e, true); })
      .then(function () {
        btn.disabled = false;
        btn.textContent = T('settings.index.reindex', '重建索引');
      });
  }

  // ---------- 文件检索（平台分流） ----------
  // macOS 走 Spotlight（系统自带，无需安装）；其它平台走 Everything/es.exe。
  // 两块互斥展示：mac 上不显示 es.exe 下载按钮，避免用户以为"文件检索坏了"。
  function loadFileSearch() {
    var isMac = platformCaps && platformCaps.platform === 'macos';
    var spotlightGroup = $('spotlightGroup');
    var everythingGroup = $('everythingGroup');
    if (spotlightGroup) spotlightGroup.hidden = !isMac;
    if (everythingGroup) everythingGroup.hidden = !!isMac;
    if (isMac) {
      loadSpotlight();
    } else {
      loadEverything();
    }
  }

  function loadSpotlight() {
    invoke('file_search_status')
      .then(renderSpotlight)
      .catch(function (e) {
        var pill = $('spotlightPill');
        if (!pill) return;
        pill.className = 'pill warn';
        pill.textContent = T('settings.spotlight.notReady', '不可用');
        $('spotlightMessage').textContent = T('settings.spotlight.checkFailed', '检测失败：') + e;
      });
  }

  function renderSpotlight(st) {
    var msg = $('spotlightMessage');
    var pill = $('spotlightPill');
    var scope = $('spotlightScope');
    if (!msg || !pill) return;
    pill.className = 'pill';
    if (st && st.ready) {
      pill.classList.add('ok');
      pill.textContent = T('settings.spotlight.ready', '可用');
      msg.textContent = T('settings.spotlight.readyDesc', 'Spotlight 索引就绪，系统自带无需安装');
    } else {
      pill.classList.add('warn');
      pill.textContent = T('settings.spotlight.notReady', '不可用');
      msg.textContent = (st && st.message) || T('settings.spotlight.notReadyDesc', '未找到 mdfind 或索引未启用');
    }
    renderSpotlightDirs(st);
  }

  // 目录列表：默认目录只读展示，用户追加的目录带「移除」按钮。
  // 默认与追加的区分由后端下发（default_dirs），前端不自己猜。
  function renderSpotlightDirs(st) {
    var scope = $('spotlightScope');
    if (!scope) return;
    scope.innerHTML = '';
    var dirs = (st && st.dirs) || [];
    var defaults = (st && st.default_dirs) || [];
    if (!dirs.length) {
      scope.textContent = T('settings.spotlight.noDirs', '（没有可检索的目录，文件检索已停用）');
      return;
    }
    dirs.forEach(function (d) {
      var isDefault = defaults.indexOf(d) >= 0;
      var line = document.createElement('div');
      line.className = 'dir-line';
      var text = document.createElement('span');
      text.className = 'mono dir-path';
      text.textContent = d;
      line.appendChild(text);
      if (isDefault) {
        var tag = document.createElement('span');
        tag.className = 'dir-tag';
        tag.textContent = T('settings.spotlight.defaultTag', '默认');
        line.appendChild(tag);
      } else {
        var rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'btn ghost dir-remove';
        rm.textContent = T('settings.spotlight.removeDir', '移除');
        rm.addEventListener('click', function () { removeSpotlightDir(d); });
        line.appendChild(rm);
      }
      scope.appendChild(line);
    });
  }

  function addSpotlightDir() {
    invoke('pick_plugin_source', { kind: 'dir' })
      .then(function (picked) {
        if (!picked) return;
        return invoke('add_file_search_dir', { path: picked })
          .then(function (st) {
            toast(T('settings.spotlight.added', '已加入检索范围：') + picked);
            renderSpotlight(st);
          });
      })
      .catch(function (e) { toast(String(e), true); });
  }

  function removeSpotlightDir(dir) {
    invoke('remove_file_search_dir', { path: dir })
      .then(function (st) {
        toast(T('settings.spotlight.removed', '已移出检索范围：') + dir);
        renderSpotlight(st);
      })
      .catch(function (e) { toast(String(e), true); });
  }

  // ---------- Everything ----------
  function loadEverything() {
    invoke('everything_status')
      .then(renderEverything)
      .catch(function (e) { toast(T('settings.everything.checkFailed', '检测 Everything 失败：') + e, true); });
  }

  var lastEverythingStatus = null;

  function renderEverything(st) {
    lastEverythingStatus = st;
    var pill = $('esPill');
    var btn = $('installEs');
    pill.className = 'pill';
    if (st.state === 'ready') {
      pill.classList.add('ok');
      pill.textContent = T('settings.everything.ready', '就绪');
      btn.textContent = T('settings.everything.reinstall', '重新安装 es.exe');
    } else if (st.state === 'mismatch') {
      pill.classList.add('danger');
      pill.textContent = T('settings.everything.mismatch', '校验失败');
      btn.textContent = T('settings.everything.redownload', '重新下载 es.exe');
    } else {
      pill.classList.add('warn');
      pill.textContent = T('settings.everything.notReady', '未就绪');
      btn.textContent = T('settings.everything.install', '下载并安装 es.exe');
    }
    $('esMessage').textContent = st.message;
    $('esPath').textContent = st.es_path || T('settings.everything.notFound', '未找到');
    $('everythingInstalled').textContent = st.everything_installed
      ? T('settings.everything.installed', '已安装 Everything')
      : T('settings.everything.notInstalled', '未检测到 Everything 本体');
    var agentBtn = $('agentInstallEs');
    if (agentBtn) agentBtn.hidden = st.state === 'ready';
    btn.disabled = false;
  }

  function installEs() {
    var btn = $('installEs');
    btn.disabled = true;
    btn.textContent = T('settings.everything.downloading', '下载中…');
    invoke('install_es')
      .then(function (path) {
        toast(T('settings.everything.installedToast', 'es.exe 已安装：') + path);
        loadEverything();
      })
      .catch(function (e) {
        toast(
          T('settings.everything.installFailed', '安装 es.exe 失败：') + e + ' ' +
          T('settings.everything.autoFailedManual', '可点「手动下载」或「从本地安装」重试。'),
          true
        );
        loadEverything();
      })
      .finally(function () { btn.disabled = false; });
  }

  function downloadEsManually() {
    if (!lastEverythingStatus) return;
    invoke('open_url', { url: lastEverythingStatus.download_es_url })
      .catch(function (e) { toast(T('settings.toast.openDownloadFailed', '打开下载页失败：') + e, true); });
  }

  function installEsFromLocal(file) {
    var btn = $('installEsLocal');
    if (!file) return;
    btn.disabled = true;
    btn.textContent = T('settings.everything.localInstalling', '安装中…');
    file.arrayBuffer()
      .then(function (buf) {
        return invoke('install_es_from_bytes', { data: Array.from(new Uint8Array(buf)) });
      })
      .then(function (path) {
        toast(T('settings.everything.installedToast', 'es.exe 已安装：') + path);
        loadEverything();
      })
      .catch(function (e) {
        toast(T('settings.everything.localInstallFailed', '本地安装失败：') + e, true);
      })
      .finally(function () {
        btn.disabled = false;
        btn.textContent = T('settings.everything.installLocal', '从本地安装');
      });
  }

  // ---------- 让 Agent 帮我安装 ----------
  // 宿主不替用户静默装环境：生成一段提示词复制到剪贴板，由用户粘贴到任意能执行
  // 本机命令的 Agent 对话里完成安装。提示词只写事实（官方来源、锁定的 sha256、
  // 目标路径），安装动作仍由用户确认的 Agent 执行。
  var ES_SHA256 = '224550eddd6f09fbae8ffe9d5e1d4bab07563a96c895fe1fc43fe60df48c0d12';

  function isEnglishUi() {
    var tag = (i18n.lang && i18n.lang()) || document.documentElement.lang || '';
    return tag === 'en-US';
  }

  function isMacPlatform() {
    return !!(platformCaps && platformCaps.platform === 'macos');
  }

  function everythingPrompt() {
    var st = lastEverythingStatus || {};
    if (isEnglishUi()) {
      return [
        'I use the efto launcher on Windows. Its file search depends on Everything and es.exe, but it is not ready.',
        'Please install it on this machine directly:',
        '',
        st.everything_installed
          ? '1. Everything is already installed; skip reinstalling it.'
          : '1. Install Everything: winget install -e --id voidtools.Everything',
        '2. Download the official command-line tool: https://www.voidtools.com/es.zip',
        '3. Extract es.exe and verify its SHA-256 is ' + ES_SHA256 +
          ' (Get-FileHash es.exe -Algorithm SHA256).',
        '4. Put es.exe at %USERPROFILE%\\.efto\\tools\\es\\es.exe (create the directory if needed).' +
          (st.state === 'mismatch'
            ? ' Delete any existing es.exe there first: the old file failed verification.'
            : ''),
        '5. Run es.exe -version to confirm it works.',
        '6. Report back when done; I will click "Recheck" in efto Settings - General.',
        '',
        'Note: es.exe must be the official build above; efto rejects it when the sha256 does not match.',
        'Do not modify PATH or use builds from other sources.'
      ].join('\n');
    }
    return [
      '我在 Windows 上使用 efto 启动器，它的文件检索依赖 Everything 和 es.exe，但当前未就绪。请直接在本机帮我安装好：',
      '',
      st.everything_installed
        ? '1. 已检测到 Everything 本体，这一步无需重装。'
        : '1. 安装 Everything 本体：winget install -e --id voidtools.Everything',
      '2. 下载官方命令行工具：https://www.voidtools.com/es.zip',
      '3. 从 zip 中解压出 es.exe，并用 PowerShell 校验 SHA-256 必须为 ' + ES_SHA256 +
        '（Get-FileHash es.exe -Algorithm SHA256）。',
      '4. 把 es.exe 放到 %USERPROFILE%\\.efto\\tools\\es\\es.exe（目录不存在就创建）。' +
        (st.state === 'mismatch' ? '如果该位置已有 es.exe，请先删除：旧文件校验不通过。' : ''),
      '5. 运行 es.exe -version 确认能执行。',
      '6. 完成后告诉我结果；我会回到 efto 的 设置 → 常规 点「重新检测」。',
      '',
      '注意：es.exe 必须是上述官方版本，sha256 不匹配时 efto 会拒绝执行；不要修改 PATH，也不要用其它来源的版本。'
    ].join('\n');
  }

  function runtimePrompt(kind) {
    var en = isEnglishUi();
    var mac = isMacPlatform();
    var name = kind === 'python' ? 'Python' : 'Node.js';
    if (en) {
      var enSteps = mac
        ? (kind === 'python'
          ? ['1. Install with Homebrew: brew install python',
             '2. Run python3 --version to confirm it works.',
             '3. Report the full path from which python3 (usually /opt/homebrew/bin/python3).']
          : ['1. Install with Homebrew: brew install node',
             '2. Run node -v to confirm it works.',
             '3. Report the full path from which node (usually /opt/homebrew/bin/node).'])
        : (kind === 'python'
          ? ['1. Install Python 3: winget install -e --id Python.Python.3.13',
             '2. Open a new terminal and run python --version to confirm it works.',
             '3. Report the full path found by where python.']
          : ['1. Install Node.js LTS: winget install -e --id OpenJS.NodeJS.LTS',
             '2. Open a new terminal and run node -v to confirm it works.',
             '3. Report the full path found by where node (usually C:\\Program Files\\nodejs\\node.exe).']);
      return [
        'I use the efto launcher on ' + (mac ? 'macOS' : 'Windows') + '. Its plugins need the ' + name +
          ' runtime, but it was not detected.',
        'Please install it on this machine directly and report the interpreter path:',
        ''
      ].concat(enSteps).concat([
        '4. I will enter that path in efto Settings - Runtime and click "Check".'
      ]).join('\n');
    }
    var zhSteps = mac
      ? (kind === 'python'
        ? ['1. 用 Homebrew 安装：brew install python',
           '2. 执行 python3 --version 确认安装成功。',
           '3. 用 which python3 查到完整路径并告诉我（通常是 /opt/homebrew/bin/python3）。']
        : ['1. 用 Homebrew 安装：brew install node',
           '2. 执行 node -v 确认安装成功。',
           '3. 用 which node 查到完整路径并告诉我（通常是 /opt/homebrew/bin/node）。'])
      : (kind === 'python'
        ? ['1. 安装 Python 3：winget install -e --id Python.Python.3.13',
           '2. 打开新的终端执行 python --version 确认安装成功。',
           '3. 用 where python 查到 python.exe 的完整路径并告诉我。']
        : ['1. 安装 Node.js LTS：winget install -e --id OpenJS.NodeJS.LTS',
           '2. 打开新的终端执行 node -v 确认安装成功。',
           '3. 用 where node 查到 node.exe 的完整路径并告诉我（通常是 C:\\Program Files\\nodejs\\node.exe）。']);
    return [
      '我在 ' + (mac ? 'macOS' : 'Windows') + ' 上使用 efto 启动器，插件需要 ' + name +
        ' 运行时，但当前未检测到。请直接在本机帮我安装，并告诉我解释器路径：',
      ''
    ].concat(zhSteps).concat([
      '4. 我会回到 efto 的 设置 → 运行时 填入该路径并点「检测」。'
    ]).join('\n');
  }

  function copyAgentPrompt(text) {
    invoke('copy_to_clipboard', { text: text })
      .then(function () {
        toast(T('settings.agent.copied', '已复制安装提示词，请到 Agent 对话中粘贴发送。'));
      })
      .catch(function (e) {
        toast(T('settings.agent.copyFailed', '复制失败：') + e, true);
      });
  }

  // ---------- 插件 ----------
  // 权限授权状态（spec 2026-12-26-plugin-grants）：插件 id -> grants 视图行
  var grantRows = {};

  function loadPlugins() {
    invoke('list_plugin_grants')
      .then(function (rows) {
        grantRows = {};
        (rows || []).forEach(function (g) { grantRows[g.plugin] = g; });
      })
      .catch(function () { grantRows = {}; })
      .then(function () { return invoke('list_plugins'); })
      .then(renderPlugins)
      .then(loadSources)
      .catch(function (e) { toast(T('settings.plugins.loadFailed', '读取插件列表失败：') + e, true); });
  }

  // ---------- 插件来源与更新（spec 2026-12-26-plugin-distribution） ----------
  // 默认不发任何网络请求：只有点「检查更新」才访问配置的 HTTPS 源。
  function renderSources(res) {
    var box = $('sourcesList');
    if (!box) return;
    var rows = [];
    (res.plugins || []).forEach(function (p) {
      var b = '<div class="row"><div class="row-text"><div class="label">' +
        esc(p.plugin) + ' <span class="plugin-version">' + esc(p.version) + '</span></div>' +
        '<div class="desc">' + esc(T('settings.sources.from', '来源')) + '：' + esc(p.source_label || '未记录') +
        (p.previous_version ? (' · ' + esc(T('settings.sources.previous', '上一版本')) + ' ' + esc(p.previous_version)) : '') +
        '</div></div>';
      if (res.updates && res.updates.length) {
        var up = res.updates.filter(function (u) { return u.id === p.plugin; })[0];
        if (up) {
          b += '<button class="btn ghost" data-source-apply="' + esc(up.id) + '">' +
            esc(TF('settings.sources.apply', { v: up.available_version }, '更新到 ' + up.available_version)) + '</button>';
        }
      }
      rows.push(b + '</div>');
    });
    (res.errors || []).forEach(function (e) {
      rows.push('<div class="row"><div class="row-text"><div class="desc" style="color:#c0392b">' + esc(e) + '</div></div></div>');
    });
    box.innerHTML = rows.join('');
  }

  var sourceUpdates = [];

  function loadSources() {
    if (!$('sourcesList')) return;
    invoke('plugin_sources')
      .then(function (res) {
        sourceUpdates = [];
        renderSources(res);
      })
      .catch(function () { /* 来源信息是附加信息，读取失败不影响插件页 */ });
  }

  // 权限区块：展示声明范围、待确认提示，并给出"授权 / 撤销"按钮。
  // 可信插件按实际来源和用户限制显示默认开放状态；仍有「撤销授权」按钮。
  function grantsBlock(p) {
    var g = grantRows[p.id];
    if (!g) return '';
    var scope = (g.scope || []).map(function (pair) {
      var on = (g.granted || []).indexOf(pair[0]) >= 0;
      return '<label class="grant-row">' +
        '<input type="checkbox" class="grant-check" data-plugin="' + esc(p.id) + '"' +
        ' value="' + esc(pair[0]) + '"' + (on ? ' checked' : '') +
        (g.pending_review ? '' : ' disabled') + ' />' +
        '<span class="grant-name">' + esc(pair[0]) + '</span>' +
        '<span class="grant-scope">' + esc(pair[1]) + '</span>' +
        '</label>';
    }).join('');
    var review = g.pending_review
      ? '<div class="hint warn grant-review">' + esc(g.reason || '') + '</div>'
      : (g.default_open
        ? '<div class="hint grant-review">' +
          esc(T('settings.plugins.grantDefaultOpen', '随附插件：默认开放它声明的全部能力，无需手动确认；仍可撤销。')) +
          '</div>'
        : '');
    if (g.trust_source) review = '<div class="hint">' + esc(g.trust_source) + '</div>' + review;
    var actions = '';
    if (g.pending_review) {
      actions = '<button class="btn ghost plugin-grant-approve" data-plugin-grant="' + esc(p.id) + '">' +
        esc(T('settings.plugins.grantApprove', '确认授权所选范围')) + '</button>';
    } else {
      actions = '<button class="btn ghost plugin-grant-revoke" data-plugin-grant-revoke="' + esc(p.id) + '">' +
        esc(T('settings.plugins.grantRevoke', '撤销授权')) + '</button>';
    }
    var declaredEmpty = !(g.declared || []).length;
    return '<details class="plugin-grants"><summary>' +
      esc(T('settings.plugins.grants', '权限')) +
      (g.pending_review
        ? ' · ' + esc(T('settings.plugins.grantPending', '待确认'))
        : (g.default_open ? ' · ' + esc(T('settings.plugins.grantDefaultOpenTag', '默认开放')) : '')) +
      '</summary>' +
      review +
      (declaredEmpty
        ? '<div class="plugin-meta">' + esc(T('settings.plugins.grantNone', '该插件未声明需要任何受控能力')) + '</div>'
        : scope + '<div class="plugin-grants-actions">' + actions + '</div>') +
      '</details>';
  }

  function renderPlugins(rows) {
    rows = rows || [];
    $('pluginCount').textContent = TF('settings.plugin.count', { n: rows.length }, '插件（' + rows.length + '）');
    var box = $('pluginList');
    if (!rows.length) {
      box.innerHTML = '<div class="empty-state">' + esc(T('settings.plugins.empty', '还没有插件。导入插件目录或 .zip 包开始使用。')) + '</div>';
      return;
    }
    box.innerHTML = rows.map(function (p) {
      var badges = [];
      if (!p.enabled) badges.push('<span class="pill">' + esc(T('settings.plugins.disabled', '已停用')) + '</span>');
      else if (p.running) badges.push('<span class="pill ok">' + esc(T('settings.plugins.running', '运行中')) + '</span>');
      if (!p.has_backend && !p.has_ui) badges.push('<span class="pill danger">' + esc(T('settings.plugins.broken', '不可执行')) + '</span>');
      var entry = (p.has_backend ? 'main' : '') +
        (p.has_backend && p.has_ui ? ' + ' : '') +
        (p.has_ui ? 'UI' : '');
      var cmdRows = (p.cmds || []).map(function (c) {
        return '<div class="plugin-cmd">' +
          '<span class="plugin-cmd-name" title="' + esc(c.label) + '">' + esc(c.cmd) + '</span>' +
          '<input class="plugin-cmd-alias" data-plugin="' + esc(p.id) + '"' +
          ' data-cmd="' + esc(c.cmd) + '" value="' + esc(c.alias || '') + '"' +
          ' placeholder="' + esc(T('settings.plugins.cmdAliasPlaceholder', '自定义触发词（可选）')) + '" spellcheck="false" />' +
          '</div>';
      }).join('');
      var cmdBlock = cmdRows
        ? '<details class="plugin-cmds"><summary>' + esc(TF('settings.plugins.cmds', { n: p.cmds.length }, '触发词（' + p.cmds.length + '）')) + '</summary>' +
          cmdRows + '</details>'
        : '';
      var problems = (p.problems || [])
        .map(function (x) { return '<div class="plugin-problem">' + esc(x) + '</div>'; })
        .join('');
      // 声明了 fileTypes 的插件可以注册到系统「打开方式」
      var assocBlock = '';
      if (p.file_types && p.file_types.length) {
        assocBlock = '<div class="plugin-meta">' + esc(T('settings.plugins.fileTypes', '可打开')) + ' ' +
          esc(p.file_types.map(function (t) { return '.' + t; }).join(' / ')) + '</div>';
        // 注册走 Windows 注册表（HKCU\Software\Classes），其它平台宿主明确报错；
        // 宿主下发 file_assoc=false 时不展示按钮（platform_info 读取失败按全量展示）
        if (!(platformCaps && platformCaps.features && platformCaps.features.file_assoc === false)) {
          assocBlock += '<button class="btn ghost plugin-assoc" data-plugin-assoc="' + esc(p.id) + '"' +
            ' data-next="' + (p.assoc ? '0' : '1') + '">' +
            esc(p.assoc ? T('settings.plugins.assocRemove', '取消「打开方式」注册') : T('settings.plugins.assocAdd', '注册到「打开方式」')) +
            '</button>';
        }
      }
      var toggle = '<button class="btn ghost plugin-toggle" data-plugin-toggle="' + esc(p.id) +
        '" data-next="' + (p.enabled ? '0' : '1') + '">' +
        esc(p.enabled ? T('settings.plugins.disable', '停用') : T('settings.plugins.enable', '启用')) +
        '</button>';
      return '<div class="plugin-item' + (p.enabled ? '' : ' is-off') + '">' +
        '<div class="plugin-avatar">' +
        esc((p.name || '?').charAt(0)) + '</div>' +
        '<div class="plugin-main">' +
        '<div class="plugin-name">' + esc(p.name) +
        '<span class="plugin-version">' + esc(p.version || '') + '</span>' + badges.join('') +
        '</div>' +
        (p.description ? '<div class="plugin-desc">' + esc(p.description) + '</div>' : '') +
        '<div class="plugin-meta">' + esc(T('settings.plugins.entry', '入口')) + ' ' + esc(entry || '—') + '</div>' +
        grantsBlock(p) +
        assocBlock +
        cmdBlock +
        problems +
        '</div>' + toggle + '</div>';
    }).join('');
  }

  function importPlugin() {
    var input = $('importPath');
    var hint = $('importHint');
    var path = input.value.trim();
    if (!path) {
      hint.className = 'hint error';
      hint.textContent = T('settings.plugins.importEmptyPath', '请填写插件目录或 .zip 文件路径');
      return;
    }
    var btn = $('importBtn');
    btn.disabled = true;
    btn.textContent = T('settings.plugins.importing', '导入中…');
    hint.className = 'hint';
    hint.textContent = T('settings.plugins.copying', '正在复制并校验清单…');
    invoke('import_plugin', { path: path })
      .then(function (r) {
        var list = r.imported || [];
        var names = list.map(function (p) { return p.name; });
        hint.className = 'hint ok';
        if (list.length === 1) {
          hint.textContent = TF('settings.plugins.imported', { name: list[0].name, version: list[0].version }, '已导入 ' + list[0].name + '（' + list[0].version + '）');
        } else {
          hint.textContent = TF('settings.plugins.importedMany', { n: list.length, names: names.join('、') }, '已导入 ' + list.length + ' 个插件：' + names.join('、'));
        }
        input.value = '';
        var problems = [];
        list.forEach(function (p) {
          (p.problems || []).forEach(function (x) { problems.push(p.name + '：' + x); });
        });
        if (problems.length) {
          hint.textContent += T('settings.plugins.importProblems', '；清单提示：') + problems.join('；');
        }
        if (r.failed && r.failed.length) {
          var skipped = r.failed.map(function (f) { return f.plugin + '（' + f.reason + '）'; });
          hint.textContent += T('settings.plugins.importSkipped', '；未导入：') + skipped.join('；');
        }
        loadPlugins();
        loadIndex();
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.plugins.importFailed', '导入失败：') + e;
      })
      .then(function () {
        btn.disabled = false;
        btn.textContent = T('settings.import.button', '导入');
      });
  }

  function pickPluginSource(kind) {
    var hint = $('importHint');
    invoke('pick_plugin_source', { kind: kind })
      .then(function (path) {
        if (!path) return;
        $('importPath').value = path;
        hint.className = 'hint';
        hint.textContent = T('settings.plugins.selected', '已选择：') + path;
      })
      .catch(function (e) { toast(T('settings.toast.pickFailed', '打开选择框失败：') + e, true); });
  }

  function openPluginDir() {
    invoke('open_plugin_dir').then(function (msg) {
      if (msg) toast(msg);
    }).catch(function (e) { toast(T('settings.plugins.openFailed', '打开插件目录失败：') + e, true); });
  }

  // ---------- 运行时 ----------
  function paintRuntime(kind, st) {
    st = st || {};
    var pill = $(kind + 'Pill');
    var desc = $(kind + 'Status');
    // 已配置且检测通过就把安装引导收起来，避免误导用户以为还得再装一次
    var guide = $(kind + 'Guide');
    if (guide) guide.hidden = !!(st.configured && st.ok);
    if (!st.configured) {
      pill.className = 'pill';
      pill.textContent = T('settings.runtime.notConfigured', '未配置');
      desc.className = 'desc mono';
      desc.textContent = T('settings.runtime.notDetected', '未检测');
      return;
    }
    if (st.ok) {
      pill.className = 'pill ok';
      pill.textContent = T('settings.runtime.available', '可用');
      desc.className = 'desc mono';
      desc.textContent = st.version || T('settings.runtime.checkPassed', '检测通过');
    } else {
      pill.className = 'pill danger';
      pill.textContent = T('settings.runtime.unavailable', '不可用');
      desc.className = 'desc mono';
      desc.textContent = st.error || T('settings.runtime.checkFailed', '检测失败');
    }
  }

  function loadRuntime() {
    invoke('runtime_status')
      .then(function (st) {
        paintRuntime('node', st.node);
        paintRuntime('python', st.python);
        // 后端在未配置时会从 PATH 自动补一个；输入框还没填就同步过来，仍可改
        if (st.node && st.node.path && !$('nodePath').value) $('nodePath').value = st.node.path;
        if (st.python && st.python.path && !$('pythonPath').value) $('pythonPath').value = st.python.path;
      })
      .catch(function (e) { toast(T('settings.runtime.loadFailed', '读取运行时状态失败：') + e, true); });
  }

  function checkRuntime(kind) {
    var path = $(kind + 'Path').value.trim();
    if (!path) {
      paintRuntime(kind, { configured: false });
      return;
    }
    var desc = $(kind + 'Status');
    desc.className = 'desc mono';
    desc.textContent = T('settings.runtime.checking', '检测中…');
    invoke('runtime_check', { runtime: kind, path: path })
      .then(function (st) { paintRuntime(kind, st); })
      .catch(function (e) {
        paintRuntime(kind, { configured: true, ok: false, error: String(e) });
      });
  }

  function saveRuntime() {
    var hint = $('runtimeHint');
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    invoke('set_settings', {
      patch: {
        node_path: $('nodePath').value.trim(),
        python_path: $('pythonPath').value.trim()
      }
    })
      .then(function () {
        hint.className = 'hint ok';
        hint.textContent = T('settings.common.saved', '已保存');
        setTimeout(function () { hint.textContent = ''; }, 2200);
        loadRuntime();
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  // ---------- 模型 ----------
  var modelSeq = 0;

  function newModelId() {
    modelSeq++;
    return 'model-' + Date.now().toString(36) + '-' + modelSeq;
  }

  // 从 DOM 读回当前表单：默认模型用单选按钮表示，只有保存时才落盘。
  function collectModels() {
    var rows = document.querySelectorAll('#modelList .model-item');
    var list = [];
    var def = '';
    for (var i = 0; i < rows.length; i++) {
      var row = rows[i];
      var m = {
        id: row.dataset.id,
        name: row.querySelector('.model-name').value.trim(),
        base_url: row.querySelector('.model-base').value.trim(),
        api_key: row.querySelector('.model-key').value,
        model: row.querySelector('.model-model').value.trim()
      };
      // 刚点“添加”还没填的空行：静默忽略，避免强迫用户删掉它才能保存
      if (!m.name && !m.base_url && !m.api_key && !m.model) continue;
      list.push(m);
      if (row.querySelector('.model-default').checked) def = m.id;
    }
    return { models: list, default_model: def };
  }

  function renderModels(s) {
    s = s || {};
    var list = s.models || [];
    var def = s.default_model || '';
    var box = $('modelList');
    if (!list.length) {
      box.innerHTML = '<div class="empty-state">' + esc(T('settings.models.empty', '还没有模型。点下方“添加”配置一个 OpenAI 兼容接口。')) + '</div>';
      return;
    }
    box.innerHTML = list.map(function (m) {
      var checked = m.id === def ? ' checked' : '';
      return '<div class="model-item" data-id="' + esc(m.id) + '">' +
        '<div class="model-head">' +
        '<input class="text-input model-name" placeholder="' + esc(T('settings.models.name.placeholder', '名称，例如 DeepSeek')) + '" value="' + esc(m.name) + '" spellcheck="false" />' +
        '<label class="model-default-label"><input type="radio" class="model-default" name="defaultModel"' + checked + ' />' + esc(T('settings.models.default', '默认')) + '</label>' +
        '<span class="model-status"></span>' +
        '<button class="btn model-test">' + esc(T('settings.models.test', '测试')) + '</button>' +
        '<button class="btn ghost model-remove">' + esc(T('settings.models.remove', '删除')) + '</button>' +
        '</div>' +
        '<div class="model-fields">' +
        '<label class="field"><span>Base URL</span><input class="text-input model-base" placeholder="' + esc(T('settings.models.url.placeholder', 'https://api.deepseek.com')) + '" value="' + esc(m.base_url) + '" spellcheck="false" /></label>' +
        '<label class="field"><span>' + esc(T('settings.models.model.label', '模型')) + '</span><input class="text-input model-model" placeholder="deepseek-flash" value="' + esc(m.model) + '" spellcheck="false" /></label>' +
        '<label class="field"><span>API Key</span><input class="text-input model-key" type="password" placeholder="' + esc(T('settings.models.key.placeholder', '本地服务可留空')) + '" value="' + esc(m.api_key) + '" spellcheck="false" /></label>' +
        '</div></div>';
    }).join('');
  }

  function addModel() {
    var state = collectModels();
    state.models.push({ id: newModelId(), name: '', base_url: '', api_key: '', model: '' });
    renderModels(state);
  }

  function removeModel(btn) {
    var row = btn.closest('.model-item');
    if (!row) return;
    var state = collectModels();
    state.models = state.models.filter(function (m) { return m.id !== row.dataset.id; });
    renderModels(state);
  }

  function testModel(btn) {
    var row = btn.closest('.model-item');
    if (!row) return;
    var status = row.querySelector('.model-status');
    var cfg = {
      id: row.dataset.id,
      name: row.querySelector('.model-name').value.trim() || T('settings.models.unnamed', '未命名'),
      base_url: row.querySelector('.model-base').value.trim(),
      api_key: row.querySelector('.model-key').value.trim(),
      model: row.querySelector('.model-model').value.trim()
    };
    if (!cfg.base_url || !cfg.model) {
      status.className = 'model-status error';
      status.textContent = T('settings.models.missing', '缺少 Base URL 或模型名');
      return;
    }
    btn.disabled = true;
    status.className = 'model-status';
    status.textContent = T('settings.models.testing', '测试中…');
    invoke('model_check', { model: cfg })
      .then(function (r) {
        status.className = 'model-status ok';
        status.textContent = TF('settings.models.available', { ms: r.latency_ms || 0 }, '可用 · ' + (r.latency_ms || 0) + ' ms');
      })
      .catch(function (e) {
        status.className = 'model-status error';
        status.textContent = String(e);
      })
      .then(function () { btn.disabled = false; });
  }

  function saveModels() {
    var state = collectModels();
    if (state.models.length && !state.default_model) state.default_model = state.models[0].id;
    var hint = $('modelsHint');
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    invoke('set_settings', { patch: { models: state.models, default_model: state.default_model } })
      .then(function () {
        hint.className = 'hint ok';
        hint.textContent = T('settings.common.saved', '已保存');
        setTimeout(function () { hint.textContent = ''; }, 2200);
        // 后端会补齐空 id / 纠正默认模型，重新读一次让界面与磁盘一致
        loadSettings();
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  // ---------- 绑定 ----------
  $('save').addEventListener('click', saveSettings);
  $('saveShot').addEventListener('click', saveSettings);
  $('clearQueryLearning').addEventListener('click', function () {
    invoke('clear_query_learning')
      .then(function () { refreshQueryLearningStatus(); })
      .catch(function (e) { toast(T('settings.toast.clearLearningFailed', '清空失败：') + e, true); });
  });

  // ---------- 结果偏好（spec 2026-12-26-result-preferences） ----------
  // 列出别名 / 固定 / 隐藏，并提供解除与恢复。
  function renderResultPrefs(p) {
    p = p || { aliases: [], pins: [], hidden: [] };
    var box = $('resultPrefsList');
    var empty = $('resultPrefsEmpty');
    if (!box) return;
    var rows = [];
    (p.aliases || []).forEach(function (a) {
      rows.push('<div class="row"><div class="row-text"><div class="label">' +
        esc(a.word) + ' → ' + esc(a.title || a.target) + '</div>' +
        '<div class="desc">' + esc(T('settings.resultPrefs.aliases', '别名')) + '</div></div>' +
        '<button type="button" class="btn ghost" data-rp-remove-alias="' + esc(a.word) + '">' +
        esc(T('settings.resultPrefs.removeAlias', '解除别名')) + '</button></div>');
    });
    (p.pins || []).forEach(function (a) {
      rows.push('<div class="row"><div class="row-text"><div class="label">' +
        esc(a.query) + ' ★ ' + esc(a.title || a.target) + '</div>' +
        '<div class="desc">' + esc(T('settings.resultPrefs.pins', '固定首选')) + '</div></div>' +
        '<button type="button" class="btn ghost" data-rp-remove-pin="' + esc(a.query) + '">' +
        esc(T('settings.resultPrefs.removePin', '解除固定')) + '</button></div>');
    });
    (p.hidden || []).forEach(function (id) {
      rows.push('<div class="row"><div class="row-text"><div class="label">' + esc(id) + '</div>' +
        '<div class="desc">' + esc(T('settings.resultPrefs.hidden', '已隐藏')) + '</div></div>' +
        '<button type="button" class="btn ghost" data-rp-unhide="' + esc(id) + '">' +
        esc(T('settings.resultPrefs.unhide', '恢复')) + '</button></div>');
    });
    box.innerHTML = rows.join('');
    if (empty) empty.hidden = rows.length > 0;
  }

  function loadResultPrefs() {
    invoke('result_prefs_state')
      .then(renderResultPrefs)
      .catch(function () { renderResultPrefs(null); });
  }

  if ($('resultPrefsList')) {
    loadResultPrefs();
    $('resultPrefsList').addEventListener('click', function (e) {
      var rmAlias = e.target.closest('[data-rp-remove-alias]');
      var rmPin = e.target.closest('[data-rp-remove-pin]');
      var un = e.target.closest('[data-rp-unhide]');
      if (rmAlias) {
        invoke('result_pref_remove_alias', { word: rmAlias.getAttribute('data-rp-remove-alias') })
          .then(renderResultPrefs).catch(function (err) { toast(String(err), true); });
      } else if (rmPin) {
        invoke('result_pref_remove_pin', { query: rmPin.getAttribute('data-rp-remove-pin') })
          .then(renderResultPrefs).catch(function (err) { toast(String(err), true); });
      } else if (un) {
        invoke('result_pref_unhide', { hit_id: un.getAttribute('data-rp-unhide') })
          .then(renderResultPrefs).catch(function (err) { toast(String(err), true); });
      }
    });
  }
  $('shotFormatSeg').addEventListener('click', function (e) {
    var btn = e.target.closest('.seg-item');
    if (!btn) return;
    paintShotFormat(btn.dataset.format);
  });
  $('shotDetectSeg').addEventListener('click', function (e) {
    var btn = e.target.closest('.seg-item');
    if (!btn) return;
    paintShotDetect(btn.dataset.detect);
  });
  $('pickShotDir').addEventListener('click', function () {
    invoke('pick_shot_dir')
      .then(function (path) {
        if (path) $('shotDir').value = path;
      })
      .catch(function (e) { toast(T('settings.toast.pickFailed', '打开选择框失败：') + e, true); });
  });

  // 勾选/取消内置工具时同步"面板顺序"列表：勾上追加到末尾、取消移除。
  // 用事件委托，省掉 9 个 checkbox 各自的监听（新增工具时也不用再改这里）。
  Object.keys(BUILTIN_TOOLS).forEach(function (id) {
    var box = toolCheckbox(id);
    if (!box) return;
    box.addEventListener('change', function () {
      reconcileToolOrder();
      renderToolOrder();
      markToolsDirty();
    });
  });
  $('addIndexDir').addEventListener('click', addIndexDir);
  $('indexDirList').addEventListener('click', function (e) {
    var btn = e.target.closest('.dir-remove');
    if (!btn) return;
    indexDirs.splice(Number(btn.dataset.i), 1);
    renderIndexDirs();
  });
  $('reindex').addEventListener('click', reindex);
  $('recheckEs').addEventListener('click', loadEverything);
  var recheckSpotlight = $('recheckSpotlight');
  if (recheckSpotlight) recheckSpotlight.addEventListener('click', loadSpotlight);
  var addSpotlightDirBtn = $('addSpotlightDir');
  if (addSpotlightDirBtn) addSpotlightDirBtn.addEventListener('click', addSpotlightDir);
  $('installEs').addEventListener('click', installEs);
  $('downloadEsManual').addEventListener('click', downloadEsManually);
  $('installEsLocal').addEventListener('click', function () { $('esLocalFile').click(); });
  $('esLocalFile').addEventListener('change', function (e) {
    var file = e.target.files && e.target.files[0];
    e.target.value = '';
    installEsFromLocal(file);
  });
  $('downloadEverything').addEventListener('click', function () {
    invoke('everything_status').then(function (st) {
      return invoke('open_url', { url: st.download_everything_url });
    }).catch(function (e) { toast(T('settings.toast.openDownloadFailed', '打开下载页失败：') + e, true); });
  });
  $('importBtn').addEventListener('click', importPlugin);
  $('pickFileBtn').addEventListener('click', function () { pickPluginSource('file'); });
  $('pickDirBtn').addEventListener('click', function () { pickPluginSource('dir'); });
  $('importPath').addEventListener('keydown', function (e) {
    if (e.key === 'Enter') importPlugin();
  });
  $('openPluginDir').addEventListener('click', openPluginDir);
  $('reloadPlugins').addEventListener('click', function () {
    loadPlugins();
    loadIndex();
  });
  // 「检查更新」：**只有用户点它**才会访问配置的 HTTPS 源（默认零请求）
  if ($('sourcesCheck')) {
    $('sourcesCheck').addEventListener('click', function () {
      toast(T('settings.sources.checking', '正在检查更新…'));
      invoke('plugin_sources_check')
        .then(function (res) {
          var list = res.updates || [];
          if (!list.length && !(res.errors || []).length) {
            toast(T('settings.sources.upToDate', '已是最新'));
          }
          // 带着更新项重新渲染（每项有"更新到 x"按钮）
          invoke('plugin_sources').then(function (base) {
            base.updates = list;
            base.errors = res.errors || [];
            renderSources(base);
          });
        })
        .catch(function (err) { toast(String(err), true); });
    });
  }
  if ($('sourcesList')) {
    $('sourcesList').addEventListener('click', function (e) {
      var btn = e.target.closest('[data-source-apply]');
      if (!btn) return;
      var id = btn.getAttribute('data-source-apply');
      btn.disabled = true;
      invoke('plugin_sources_apply', { plugin: id })
        .then(function (res) {
          toast(TF('settings.sources.applied', { v: res.version }, '已更新到 ' + res.version));
          loadPlugins();
        })
        .catch(function (err) {
          btn.disabled = false;
          toast(String(err), true);
        });
    });
  }

  // ---------- 配置迁移（spec 2026-12-26-settings-portability） ----------
  // 导出：白名单字段（不含密钥/授权/历史/剪贴板/索引/本机路径）。导入：先预览再确认。
  var portableText = '';
  function renderPortablePreview(pv) {
    var row = $('portablePreviewRow');
    var box = $('portablePreview');
    if (!row || !box) return;
    row.hidden = false;
    var add = 0, over = 0, same = 0, conflict = 0, unsupported = 0;
    (pv.items || []).forEach(function (i) {
      if (i.action === 'add') add++;
      else if (i.action === 'overwrite') over++;
      else if (i.action === 'same') same++;
      else if (i.action === 'conflict') conflict++;
      else if (i.action === 'unsupported') unsupported++;
    });
    box.textContent = TF('settings.portable.preview', {
      add: add, over: over, same: same, conflict: conflict, unsupported: unsupported
    }, '新增 ' + add + ' · 覆盖 ' + over + ' · 相同 ' + same +
       ' · 冲突 ' + conflict + '（跳过） · 不支持 ' + unsupported);
  }
  if ($('portableExport')) {
    $('portableExport').addEventListener('click', function () {
      invoke('portable_export')
        .then(function (res) {
          portableText = (res && res.text) || '';
          toast(res && res.written ? (T('settings.portable.exported', '已导出') + ' ' + res.path)
            : T('settings.portable.exportNotSaved', '已生成导出内容（未保存到文件）'));
        })
        .catch(function (e) { toast(String(e), true); });
    });
  }
  if ($('portableImport')) {
    $('portableImport').addEventListener('click', function () {
      invoke('portable_pick_file')
        .then(function (text) {
          if (text == null) return; // 取消
          portableText = text;
          return invoke('portable_preview', { text: text }).then(function (pv) {
            renderPortablePreview(pv);
          });
        })
        .catch(function (e) { toast(String(e), true); });
    });
  }
  if ($('portableApply')) {
    $('portableApply').addEventListener('click', function () {
      if (!portableText) return;
      invoke('portable_apply', { text: portableText })
        .then(function (res) {
          toast(TF('settings.portable.applied', { n: res.applied }, '已应用 ' + res.applied + ' 项'));
          if ($('portablePreviewRow')) $('portablePreviewRow').hidden = true;
          portableText = '';
          loadSettings && loadSettings();
        })
        .catch(function (e) { toast(String(e), true); });
    });
  }
  if ($('portableCancel')) {
    $('portableCancel').addEventListener('click', function () {
      portableText = '';
      var row = $('portablePreviewRow');
      if (row) row.hidden = true;
    });
  }
  // 启用 / 停用：停用后不再加载，立即从搜索结果消失
  $('pluginList').addEventListener('click', function (e) {
    // 权限：确认授权（勾选的声明范围）/ 撤销授权
    var approveBtn = e.target.closest('[data-plugin-grant]');
    if (approveBtn) {
      var pluginId = approveBtn.getAttribute('data-plugin-grant');
      var checked = [];
      var box = approveBtn.closest('.plugin-grants');
      if (box) {
        box.querySelectorAll('.grant-check').forEach(function (c) {
          if (c.checked) checked.push(c.value);
        });
      }
      approveBtn.disabled = true;
      invoke('approve_plugin_grants', { plugin: pluginId, granted: checked })
        .then(function () {
          toast(T('settings.toast.grantsApproved', '已保存授权'));
          loadPlugins();
        })
        .catch(function (err) {
          approveBtn.disabled = false;
          toast(String(err), true);
        });
      return;
    }
    var revokeBtn = e.target.closest('[data-plugin-grant-revoke]');
    if (revokeBtn) {
      revokeBtn.disabled = true;
      invoke('revoke_plugin_grants', { plugin: revokeBtn.getAttribute('data-plugin-grant-revoke') })
        .then(function () {
          toast(T('settings.toast.grantsRevoked', '已撤销授权'));
          loadPlugins();
        })
        .catch(function (err) {
          revokeBtn.disabled = false;
          toast(String(err), true);
        });
      return;
    }
    var assocBtn = e.target.closest('[data-plugin-assoc]');
    if (assocBtn) {
      var registering = assocBtn.getAttribute('data-next') === '1';
      assocBtn.disabled = true;
      invoke(registering ? 'register_file_assoc' : 'unregister_file_assoc', {
        plugin: assocBtn.getAttribute('data-plugin-assoc')
      })
        .then(function (rows) {
          renderPlugins(rows);
          toast(registering
            ? T('settings.toast.assocRegistered', '已注册到「打开方式」')
            : T('settings.toast.assocRemoved', '已取消「打开方式」注册'));
        })
        .catch(function (err) {
          assocBtn.disabled = false;
          toast(String(err), true);
        });
      return;
    }
    var btn = e.target.closest('[data-plugin-toggle]');
    if (!btn) return;
    var enabling = btn.getAttribute('data-next') === '1';
    btn.disabled = true;
    invoke('set_plugin_enabled', { plugin: btn.getAttribute('data-plugin-toggle'), enabled: enabling })
      .then(function (rows) {
        renderPlugins(rows);
        toast(enabling ? T('settings.toast.pluginEnabled', '已启用') : T('settings.toast.pluginDisabled', '已停用'));
      })
      .catch(function (err) {
        btn.disabled = false;
        toast(T('settings.toast.pluginToggleFailed', '切换插件状态失败：') + err, true);
      });
  });
  // 改完失焦即保存：空值表示恢复清单里的原触发词
  $('pluginList').addEventListener('change', function (e) {
    var el = e.target;
    if (!el || !el.classList.contains('plugin-cmd-alias')) return;
    var alias = el.value.trim();
    invoke('set_plugin_cmd_alias', {
      plugin: el.dataset.plugin,
      cmd: el.dataset.cmd,
      alias: alias
    })
      .then(function (saved) {
        el.value = saved || '';
        toast(saved ? T('settings.toast.aliasSaved', '已保存触发词：') + saved : T('settings.toast.aliasReset', '已恢复原触发词'));
      })
      .catch(function (err) {
        toast(String(err), true);
      });
  });
  $('agentInstallEs').addEventListener('click', function () {
    copyAgentPrompt(everythingPrompt());
  });
  $('nodeAgent').addEventListener('click', function () {
    copyAgentPrompt(runtimePrompt('node'));
  });
  $('pythonAgent').addEventListener('click', function () {
    copyAgentPrompt(runtimePrompt('python'));
  });
  $('checkNode').addEventListener('click', function () { checkRuntime('node'); });
  $('checkPython').addEventListener('click', function () { checkRuntime('python'); });
  $('nodePath').addEventListener('keydown', function (e) {
    if (e.key === 'Enter') checkRuntime('node');
  });
  $('pythonPath').addEventListener('keydown', function (e) {
    if (e.key === 'Enter') checkRuntime('python');
  });
  $('saveRuntime').addEventListener('click', saveRuntime);
  document.querySelectorAll('.runtime-guide .link-btn[data-url]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      invoke('open_url', { url: btn.dataset.url }).catch(function (e) {
        toast(T('settings.runtime.openFailed', '打开下载页失败：') + e, true);
      });
    });
  });
  $('addModel').addEventListener('click', addModel);
  $('saveModels').addEventListener('click', saveModels);
  $('modelList').addEventListener('click', function (e) {
    var t = e.target;
    if (t.classList.contains('model-remove')) removeModel(t);
    else if (t.classList.contains('model-test')) testModel(t);
  });

  $('themeSeg').addEventListener('click', function (e) {
    var btn = e.target.closest('.seg-item');
    if (!btn) return;
    chooseTheme(btn.dataset.theme);
  });

  // 外观三项即时生效，不依赖底部“保存”
  $('appearanceAccent').addEventListener('change', applyAppearance);
  $('appearanceAccentReset').addEventListener('click', function () {
    $('appearanceAccent').value = '';
    applyAppearance();
  });
  $('appearanceOpacity').addEventListener('input', function () {
    $('appearanceOpacityValue').textContent = $('appearanceOpacity').value + '%';
  });
  $('appearanceOpacity').addEventListener('change', applyAppearance);
  $('appearanceScaleSeg').addEventListener('click', function (e) {
    var btn = e.target.closest('.seg-item');
    if (!btn) return;
    paintAppearanceScale(Number(btn.dataset.scale));
    applyAppearance();
  });

  $('commandModeSeg').addEventListener('click', function (e) {
    var btn = e.target.closest('.seg-item');
    if (!btn) return;
    paintCommandMode(btn.dataset.mode);
  });

  // 检测命令分组：用表单里尚未保存的值真跑一条 echo，通过后给出 Shell 实际路径
  $('checkCommand').addEventListener('click', function () {
    var btn = $('checkCommand');
    btn.disabled = true;
    invoke('command_check', {
      shell: $('commandShell').value,
      path: $('commandShellPath').value.trim(),
      distro: $('commandWslDistro').value.trim(),
      customArgs: $('commandCustomArgs').value.trim()
    })
      .then(function (r) {
        toast(T('settings.command.checkPassed', '检测通过：') + ((r && (r.sample || r.path)) || $('commandShell').value));
      })
      .catch(function (e) {
        toast(T('settings.command.checkFailed', '检测失败：') + e, true);
      })
      .then(function () { btn.disabled = false; });
  });

  // “检索收藏夹”即时生效：勾选/取消立刻写回，不需要再滚到底部点“保存”。
  $('enableBookmarks').addEventListener('change', function () {
    var on = $('enableBookmarks').checked;
    invoke('set_settings', { patch: { enable_bookmarks: on } })
      .then(function () { toast(on ? T('settings.bookmarks.on', '已开启收藏夹检索') : T('settings.bookmarks.off', '已关闭收藏夹检索')); })
      .catch(function (e) { toast(T('settings.common.saveFailed', '保存失败：') + e, true); });
  });

  // 开机启动同样即时生效：注册表本身就是事实来源，不走「保存」
  $('autostart').addEventListener('change', toggleAutostart);

  // 语言切换：后端会重建托盘/窗口标题并广播给其它窗口；本窗口直接重载，重新加载词典
  $('languageSelect').addEventListener('change', function () {
    var lang = $('languageSelect').value;
    invoke('set_settings', { patch: { language: lang } })
      .then(function () { location.reload(); })
      .catch(function (e) { toast(T('settings.common.saveFailed', '保存失败：') + e, true); });
  });

  // ---------- 片段 ----------
  var snippets = [];
  var engines = [];

  function escHtml(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function renderSnippets() {
    var box = $('snippetList');
    if (!snippets.length) {
      box.innerHTML = '<div class="snippet-empty">' +
        escHtml(T('settings.snippets.empty', '还没有片段。点下方“添加”创建第一条。')) + '</div>';
      return;
    }
    box.innerHTML = snippets.map(function (s, i) {
      return '<div class="snippet-row" data-i="' + i + '">' +
        '<div class="snippet-head">' +
        '<input class="text-input tiny" data-k="keyword" spellcheck="false" value="' + escHtml(s.keyword) + '" placeholder="' + escHtml(T('settings.snippets.keyword', '关键词')) + '" />' +
        '<input class="text-input" data-k="title" value="' + escHtml(s.title) + '" placeholder="' + escHtml(T('settings.snippets.title', '标题（可选）')) + '" />' +
        '<button class="btn ghost snippet-remove" data-i="' + i + '">' + escHtml(T('settings.snippets.remove', '移除')) + '</button>' +
        '</div>' +
        '<textarea class="text-input snippet-body" data-k="body" rows="3" placeholder="' + escHtml(T('settings.snippets.body', '展开后的正文')) + '">' + escHtml(s.body) + '</textarea>' +
        '</div>';
    }).join('');
  }

  function loadSnippets() {
    invoke('snippets_list')
      .then(function (list) {
        snippets = list || [];
        renderSnippets();
      })
      .catch(function (e) {
        $('snippetsHint').textContent = String(e);
      });
  }

  function saveSnippets() {
    var hint = $('snippetsHint');
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    invoke('snippets_save', { items: snippets })
      .then(function (n) {
        hint.className = 'hint ok';
        hint.textContent = TF('settings.snippets.saved', { n: n }, '已保存 ' + n + ' 条片段');
        setTimeout(function () { hint.textContent = ''; }, 2200);
        loadSnippets();
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  $('addSnippet').addEventListener('click', function () {
    snippets.push({ id: '', keyword: '', title: '', body: '' });
    renderSnippets();
    var rows = $('snippetList').querySelectorAll('.snippet-row');
    var last = rows[rows.length - 1];
    if (last) last.querySelector('input[data-k="keyword"]').focus();
  });

  $('snippetList').addEventListener('input', function (e) {
    var row = e.target.closest('.snippet-row');
    var key = e.target.dataset.k;
    if (!row || !key) return;
    var item = snippets[Number(row.dataset.i)];
    if (item) item[key] = e.target.value;
  });

  $('snippetList').addEventListener('click', function (e) {
    var btn = e.target.closest('.snippet-remove');
    if (!btn) return;
    snippets.splice(Number(btn.dataset.i), 1);
    renderSnippets();
  });

  $('saveSnippets').addEventListener('click', saveSnippets);

  // ---------- 网页搜索 ----------
  function renderEngineSelect(active) {
    var box = $('webSearchEngine');
    if (!engines.length) {
      box.innerHTML = '<option value="">' + escHtml(T('settings.search.engine.empty', '没有可用的搜索引擎')) + '</option>';
      return;
    }
    box.innerHTML = engines.map(function (e) {
      return '<option value="' + escHtml(e.keyword) + '">' +
        escHtml(e.name) + '（' + escHtml(e.keyword) + '）</option>';
    }).join('');
    box.value = active || engines[0].keyword;
  }

  function renderEngines() {
    var box = $('engineList');
    if (!engines.length) {
      box.innerHTML = '<div class="snippet-empty">' +
        escHtml(T('settings.search.empty', '还没有搜索引擎，点下方“添加”创建。')) + '</div>';
      return;
    }
    box.innerHTML = engines.map(function (e, i) {
      return '<div class="snippet-row" data-i="' + i + '">' +
        '<div class="snippet-head">' +
        '<input class="text-input tiny" data-k="keyword" spellcheck="false" value="' + escHtml(e.keyword) + '" placeholder="' + escHtml(T('settings.search.keyword', '触发词')) + '" />' +
        '<input class="text-input" data-k="name" value="' + escHtml(e.name) + '" placeholder="' + escHtml(T('settings.search.name', '名称')) + '" />' +
        '<button class="btn ghost snippet-remove" data-i="' + i + '">' + escHtml(T('settings.snippets.remove', '移除')) + '</button>' +
        '</div>' +
        '<input class="text-input engine-url" data-k="url" spellcheck="false" value="' + escHtml(e.url) + '" placeholder="https://example.com/search?q={q}" />' +
        '</div>';
    }).join('');
  }

  function saveSearch() {
    var hint = $('searchHint');
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    invoke('set_settings', {
      patch: {
        web_searches: engines,
        web_search_fallback: $('webSearchFallback').checked,
        web_search_engine: $('webSearchEngine').value
      }
    })
      .then(function () { return invoke('get_settings'); })
      .then(function (s) {
        engines = (s.web_searches || []).slice();
        renderEngines();
        renderEngineSelect(s.web_search_engine || '');
        hint.className = 'hint ok';
        hint.textContent = T('settings.search.saved', '已保存（无效项已忽略）');
        setTimeout(function () { hint.textContent = ''; }, 2200);
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  $('addEngine').addEventListener('click', function () {
    engines.push({ keyword: '', name: '', url: '' });
    renderEngines();
    var rows = $('engineList').querySelectorAll('.snippet-row');
    var last = rows[rows.length - 1];
    if (last) last.querySelector('input[data-k="keyword"]').focus();
  });

  $('engineList').addEventListener('input', function (e) {
    var row = e.target.closest('.snippet-row');
    var key = e.target.dataset.k;
    if (!row || !key) return;
    var item = engines[Number(row.dataset.i)];
    if (item) item[key] = e.target.value;
  });

  $('engineList').addEventListener('click', function (e) {
    var btn = e.target.closest('.snippet-remove');
    if (!btn) return;
    engines.splice(Number(btn.dataset.i), 1);
    renderEngines();
    renderEngineSelect('');
  });

  $('saveSearch').addEventListener('click', saveSearch);

  // ---------- 单项热键 ----------
  var HOTKEY_TOOLS = [
    ['screenshot', 'hkScreenshot'],
    ['clipboard', 'hkClipboard'],
    ['lock_screen', 'hkLockScreen'],
    ['tile_windows', 'hkTileWindows'],
    ['shortcut_guide', 'hkShortcutGuide'],
    ['snippets', 'hkSnippets'],
    ['file_buffer', 'hkFileBuffer'],
    ['color_picker', 'hkColorPicker'],
    ['sticky_note', 'hkStickyNote'],
    ['system_status', 'hkSystemStatus']
  ];

  // 把 KeyboardEvent 转成 Tauri global-shortcut 的写法（Ctrl+Alt+1、Alt+Space）。
  // e.code 本身就是 global-hotkey 认的键名，只有字母/数字要剥掉 Key/Digit 前缀；
  // 单按修饰键不产出结果，避免录成 "Ctrl+ControlLeft"。
  function accelFromEvent(e) {
    var code = e.code || '';
    if (/^(Control|Alt|Shift|Meta|OS)(Left|Right)$/.test(code)) return '';
    var key = '';
    if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
    else if (/^Digit[0-9]$/.test(code)) key = code.slice(5);
    else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code) || code === 'Space' ||
      code === 'Enter' || code === 'Tab' || code === 'Backspace' ||
      code === 'Delete' || code === 'Escape' || /^Arrow(Up|Down|Left|Right)$/.test(code)) key = code;
    if (!key) return '';
    var mods = [];
    if (e.ctrlKey) mods.push('Ctrl');
    if (e.altKey) mods.push('Alt');
    if (e.shiftKey) mods.push('Shift');
    if (e.metaKey) mods.push('Super');
    // 裸字母/数字当全局热键会吞掉正常输入，必须带修饰键；功能键例外。
    if (!mods.length && !/^F\d+$/.test(key)) return '';
    return mods.concat(key).join('+');
  }

  function bindHotkeyCapture(id) {
    var el = $(id);
    if (!el) return;
    el.addEventListener('keydown', function (e) {
      // Tab / Shift+Tab 留给浏览器切焦点，其余按键一律吞掉，避免往框里敲字符
      if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.metaKey) return;
      e.preventDefault();
      if ((e.key === 'Backspace' || e.key === 'Delete' || e.key === 'Escape') &&
        !e.ctrlKey && !e.altKey && !e.metaKey) {
        el.value = '';
        return;
      }
      var accel = accelFromEvent(e);
      if (accel) el.value = accel;
    });
  }

  HOTKEY_TOOLS.forEach(function (pair) { bindHotkeyCapture(pair[1]); });
  // 通用动作热键与划词翻译热键同样是"按键捕获"输入框
  bindHotkeyCapture('uaHotkey');
  bindHotkeyCapture('stHotkey');

  function saveHotkeys() {
    var hint = $('hotkeysHint');
    var map = {};
    HOTKEY_TOOLS.forEach(function (pair) {
      var v = $(pair[1]).value.trim();
      if (v) map[pair[0]] = v;
    });
    hint.className = 'hint';
    hint.textContent = T('settings.common.saving', '保存中…');
    invoke('set_settings', { patch: { tool_hotkeys: map } })
      .then(function () {
        hint.className = 'hint ok';
        hint.textContent = T('settings.hotkeys.saved', '已保存；重复或无效的键位会被忽略');
        setTimeout(function () { hint.textContent = ''; }, 2600);
      })
      .catch(function (e) {
        hint.className = 'hint error';
        hint.textContent = T('settings.common.saveFailed', '保存失败：') + e;
      });
  }

  $('saveHotkeys').addEventListener('click', saveHotkeys);

  // ---------- 工作流（spec 2026-12-27-workflow-editor） ----------
  // 编辑器只负责编辑与展示；校验、持久化、串行执行都在宿主（workflow_* 命令）。
  var wfState = { catalog: [], max_steps: 10, template: null, workflows: [] };
  var wfDraft = null;
  var wfDraftSource = '';   // 当前草稿对应的已保存名称；空 = 新工作流
  var wfDirty = false;
  var wfRunning = false, wfRunId = '';
  var wfCancelRequested = false;
  var wfDeleteArmed = false;
  var wfLastOutput = '';

  function wfClone(obj) {
    return obj == null ? obj : JSON.parse(JSON.stringify(obj));
  }

  function wfCatalogTitle(id) {
    var list = wfState.catalog || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i].id === id) return list[i].title;
    }
    return id;
  }

  function wfSavedByName(name) {
    var list = wfState.workflows || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i].name === name) return list[i];
    }
    return null;
  }

  function wfMarkDirty(v) {
    wfDirty = !!v;
  }

  window.wfIsDirty = function () { return !!wfDraft && wfDirty; };
  window.wfDiscardDraft = function () {
    wfDraft = null;
    wfDraftSource = '';
    wfDirty = false;
    wfDeleteArmed = false;
    var editor = $('wfEditorGroup');
    if (editor) editor.hidden = true;
    var result = $('wfResultGroup');
    if (result) result.hidden = true;
  };

  function wfSetHint(text, kind) {
    var hint = $('wfHint');
    if (!hint) return;
    hint.className = 'hint' + (kind ? ' ' + kind : '');
    hint.textContent = text || '';
  }

  function renderWfList() {
    var box = $('wfList');
    if (!box) return;
    var list = wfState.workflows || [];
    if (!list.length) {
      box.innerHTML = '<div class="snippet-empty">' +
        escHtml(T('settings.wf.empty', '还没有工作流，点下方「空白」或模板新建。')) + '</div>';
      return;
    }
    box.innerHTML = list.map(function (w) {
      var summary = (w.steps || []).map(function (s) { return s.action; }).join(' → ');
      var active = w.name === wfDraftSource ? ' active' : '';
      return '<div class="wf-item' + active + '" data-name="' + escHtml(w.name) + '">' +
        '<div class="wf-item-text">' +
        '<div class="label">' + escHtml(w.name) + '</div>' +
        '<div class="desc">' + escHtml(w.trigger) + ' · ' + (w.steps || []).length + ' 步 · ' + escHtml(summary) + '</div>' +
        '</div>' +
        '<span class="row-actions"><button type="button" class="btn ghost wf-open" data-name="' + escHtml(w.name) + '">' +
        escHtml(T('settings.wf.edit', '编辑')) + '</button></span>' +
        '</div>';
    }).join('');
  }

  function wfUpdateCount() {
    var el = $('wfStepCount');
    if (!el || !wfDraft) return;
    var n = wfDraft.steps.length;
    el.textContent = TF('settings.wf.stepCount', { n: n, max: wfState.max_steps || 10 },
      '共 ' + n + ' / ' + (wfState.max_steps || 10) + ' 步');
    var add = $('wfAddStep');
    if (add) add.disabled = n >= (wfState.max_steps || 10);
  }

  function renderWfSteps() {
    var box = $('wfSteps');
    if (!box || !wfDraft) return;
    var catalog = wfState.catalog || [];
    var max = wfState.max_steps || 10;
    box.innerHTML = wfDraft.steps.map(function (step, i) {
      var isFirst = i === 0;
      var kind = step.input && step.input.kind === 'previous' && !isFirst ? 'previous' : 'constant';
      var actionOptions = catalog.map(function (c) {
        return '<option value="' + escHtml(c.id) + '"' + (c.id === step.action ? ' selected' : '') + '>' +
          escHtml(c.title + ' (' + c.id + ')') + '</option>';
      }).join('');
      var kindOptions = '<option value="constant"' + (kind === 'constant' ? ' selected' : '') + '>' +
        escHtml(T('settings.wf.input.constant', '常量')) + '</option>' +
        '<option value="previous"' + (kind === 'previous' ? ' selected' : '') + '>' +
        escHtml(T('settings.wf.input.previous', '上一步输出')) + '</option>';
      var inputBox = '';
      if (kind === 'constant') {
        inputBox = '<textarea class="text-input wf-const" data-i="' + i + '" data-k="text" spellcheck="false" placeholder="' +
          escHtml(T('settings.wf.constantPlaceholder', '常量文本（会本地保存）')) + '">' +
          escHtml((step.input && step.input.text) || '') + '</textarea>';
      } else {
        inputBox = '<div class="desc wf-prev-note">' + escHtml(T('settings.wf.previousNote', '使用上一步的输出作为输入')) + '</div>';
      }
      return '<div class="wf-step" data-i="' + i + '">' +
        '<div class="wf-step-head">' +
        '<span class="wf-step-no">' + escHtml(TF('settings.wf.stepNo', { n: i + 1 }, '第 ' + (i + 1) + ' 步')) + '</span>' +
        '<select class="text-input wf-action" data-i="' + i + '" data-k="action">' + actionOptions + '</select>' +
        '<select class="text-input wf-kind" data-i="' + i + '" data-k="kind"' + (isFirst ? ' disabled' : '') + '>' +
        kindOptions + '</select>' +
        '<span class="row-actions">' +
        '<button type="button" class="btn ghost" data-act="up" data-i="' + i + '"' + (isFirst ? ' disabled' : '') + '>' +
        escHtml(T('settings.wf.up', '上移')) + '</button>' +
        '<button type="button" class="btn ghost" data-act="down" data-i="' + i + '"' + (i >= wfDraft.steps.length - 1 ? ' disabled' : '') + '>' +
        escHtml(T('settings.wf.down', '下移')) + '</button>' +
        '<button type="button" class="btn ghost" data-act="remove" data-i="' + i + '"' + (wfDraft.steps.length <= 1 ? ' disabled' : '') + '>' +
        escHtml(T('settings.wf.remove', '删除')) + '</button>' +
        '</span>' +
        '</div>' +
        inputBox +
        '</div>';
    }).join('');
    if (max <= 1) box.classList.add('single');
    wfUpdateCount();
  }

  function renderWfEditor() {
    var editor = $('wfEditorGroup');
    if (!editor) return;
    if (!wfDraft) {
      editor.hidden = true;
      return;
    }
    editor.hidden = false;
    var name = $('wfName');
    var trigger = $('wfTrigger');
    if (document.activeElement !== name) name.value = wfDraft.name || '';
    if (document.activeElement !== trigger) trigger.value = wfDraft.trigger || '';
    renderWfSteps();
    var delRow = $('wfDeleteRow');
    if (delRow) delRow.hidden = !wfDeleteArmed || !wfDraftSource;
    var delText = $('wfDeleteText');
    if (delText && wfDraftSource) {
      delText.textContent = TF('settings.wf.deleteText', { name: wfDraftSource },
        '确认删除「' + wfDraftSource + '」？删除后不可恢复。');
    }
    var delBtn = $('wfDelete');
    if (delBtn) delBtn.disabled = !wfDraftSource;
    var dupBtn = $('wfDuplicate');
    if (dupBtn) dupBtn.disabled = !wfDraft || wfRunning;
  }

  function updateWfRunButtons() {
    var run = $('wfRun');
    var cancel = $('wfCancel');
    var save = $('wfSave');
    if (run) run.disabled = wfRunning;
    if (cancel) cancel.disabled = !wfRunning;
    if (save) save.disabled = wfRunning;
    var dup = $('wfDuplicate');
    if (dup) dup.disabled = !wfDraft || wfRunning;
  }

  function loadWorkflows() {
    return invoke('workflow_state')
      .then(function (st) {
        wfState = {
          catalog: (st && st.catalog) || [],
          max_steps: (st && st.max_steps) || 10,
          template: (st && st.template) || null,
          workflows: (st && st.workflows) || []
        };
        renderWfList();
        if (wfDraft) renderWfEditor();
        updateWfRunButtons();
      })
      .catch(function (e) {
        var box = $('wfList');
        if (box) {
          box.innerHTML = '<div class="snippet-empty">' + escHtml(String(e)) + '</div>';
        }
        toast(T('settings.wf.runFailed', '试运行失败：') + e, true);
      });
  }

  function wfOpenSaved(name) {
    var saved = wfSavedByName(name);
    if (!saved) return;
    wfDraft = wfClone(saved);
    wfDraftSource = saved.name;
    wfMarkDirty(false);
    wfDeleteArmed = false;
    wfSetHint('', '');
    $('wfResultGroup').hidden = true;
    renderWfList();
    renderWfEditor();
    updateWfRunButtons();
  }

  function wfStartBlank() {
    var catalog = wfState.catalog || [];
    var first = catalog.length ? catalog[0].id : 'wf.trim';
    wfDraft = {
      name: '',
      trigger: '',
      steps: [{ action: first, input: { kind: 'constant', text: '' } }]
    };
    wfDraftSource = '';
    wfMarkDirty(false);
    wfDeleteArmed = false;
    wfSetHint('', '');
    $('wfResultGroup').hidden = true;
    renderWfList();
    renderWfEditor();
    updateWfRunButtons();
    var nameInput = $('wfName');
    if (nameInput) nameInput.focus();
  }

  function wfStartTemplate() {
    if (!wfState.template) {
      wfStartBlank();
      return;
    }
    wfDraft = wfClone(wfState.template);
    wfDraft.name = '';
    wfDraft.trigger = '';
    wfDraftSource = '';
    wfMarkDirty(true);
    wfDeleteArmed = false;
    wfSetHint('', '');
    $('wfResultGroup').hidden = true;
    renderWfList();
    renderWfEditor();
    updateWfRunButtons();
    var nameInput = $('wfName');
    if (nameInput) nameInput.focus();
  }

  function wfSave() {
    if (!wfDraft || wfRunning) return;
    var payload = {
      name: wfDraft.name,
      trigger: wfDraft.trigger,
      steps: wfDraft.steps
    };
    var editing = !!wfDraftSource;
    var cmd = editing ? 'workflow_replace' : 'workflow_save';
    if (editing) payload.previous_name = wfDraftSource;
    wfSetHint(T('settings.common.saving', '保存中…'), '');
    invoke(cmd, { workflow: payload })
      .then(function (saved) {
        return loadWorkflows().then(function () {
          if (saved && saved.name) {
            wfDraft = wfClone(saved);
            wfDraftSource = saved.name;
            wfMarkDirty(false);
            wfDeleteArmed = false;
            renderWfList();
            renderWfEditor();
            updateWfRunButtons();
            wfSetHint(T('settings.wf.savedOk', '已保存'), 'ok');
            toast(T('settings.wf.savedOk', '已保存'));
          }
        });
      })
      .catch(function (e) {
        // 失败保留草稿与旧版本，只显示原因
        wfSetHint(T('settings.wf.saveFailed', '保存失败：') + e, 'error');
        toast(T('settings.wf.saveFailed', '保存失败：') + e, true);
      });
  }

  function wfUniqueCopyName(base) {
    var names = (wfState.workflows || []).map(function (w) { return w.name; });
    var stem = (base || 'workflow').trim() || 'workflow';
    var candidate = stem + ' 副本';
    var n = 2;
    while (names.indexOf(candidate) >= 0) {
      candidate = stem + ' 副本 ' + n;
      n++;
    }
    return candidate;
  }

  function wfUniqueTrigger(base) {
    var used = (wfState.workflows || []).map(function (w) { return w.trigger; });
    var stem = (base || 'wf').trim() || 'wf';
    var candidate = stem + '2';
    var n = 3;
    while (used.indexOf(candidate) >= 0) {
      candidate = stem + n;
      n++;
    }
    return candidate;
  }

  function wfDuplicate() {
    if (!wfDraft || wfRunning) return;
    var newName = wfUniqueCopyName(wfDraft.name);
    var newTrigger = wfUniqueTrigger(wfDraft.trigger);
    var payload = { name: newName, trigger: newTrigger, steps: wfDraft.steps };
    wfSetHint(T('settings.common.saving', '保存中…'), '');
    invoke('workflow_save', { workflow: payload })
      .then(function (saved) {
        return loadWorkflows().then(function () {
          wfDraft = wfClone(saved);
          wfDraftSource = saved.name;
          wfMarkDirty(false);
          wfDeleteArmed = false;
          renderWfList();
          renderWfEditor();
          updateWfRunButtons();
          var msg = TF('settings.wf.copyDone', { name: saved.name, trigger: saved.trigger },
            '已复制并保存为「' + saved.name + '」（触发词 ' + saved.trigger + '）');
          wfSetHint(msg, 'ok');
          toast(msg);
        });
      })
      .catch(function (e) {
        wfSetHint(T('settings.wf.copyFailed', '复制失败：') + e, 'error');
        toast(T('settings.wf.copyFailed', '复制失败：') + e, true);
      });
  }

  function wfArmDelete() {
    if (!wfDraftSource) return;
    wfDeleteArmed = true;
    renderWfEditor();
    var confirmBtn = $('wfDeleteConfirm');
    if (confirmBtn) confirmBtn.focus();
  }

  function wfCancelDelete() {
    wfDeleteArmed = false;
    renderWfEditor();
  }

  function wfDelete() {
    if (!wfDraftSource) return;
    var name = wfDraftSource;
    invoke('workflow_remove', { name: name })
      .then(function () {
        wfDraft = null;
        wfDraftSource = '';
        wfDirty = false;
        wfDeleteArmed = false;
        $('wfEditorGroup').hidden = true;
        $('wfResultGroup').hidden = true;
        return loadWorkflows().then(function () {
          renderWfList();
          toast(T('settings.wf.deleted', '已删除'));
        });
      })
      .catch(function (e) {
        wfSetHint(T('settings.wf.saveFailed', '保存失败：') + e, 'error');
        toast(T('settings.wf.saveFailed', '保存失败：') + e, true);
      });
  }

  function wfRenderResultSteps(out, steps) {
    var box = $('wfResultList');
    if (!box) return;
    var executed = {};
    (out.steps || []).forEach(function (s) { executed[s.index] = s; });
    var html = '';
    for (var i = 0; i < steps.length; i++) {
      var st = steps[i];
      var ex = executed[i];
      var statusClass = 'pill';
      var statusText = T('settings.wf.status.skip', '未执行');
      if (ex && ex.ok) {
        statusClass = 'pill ok';
        statusText = T('settings.wf.status.ok', '成功');
      } else if (ex && !ex.ok) {
        statusClass = 'pill danger';
        statusText = T('settings.wf.status.fail', '失败');
      }
      var detail = '';
      if (ex && ex.ok) {
        detail = ex.output || '';
      } else if (ex && !ex.ok) {
        detail = T('settings.wf.errorPrefix', '原因：') + (ex.error || '');
      }
      html += '<div class="wf-result-step" data-i="' + i + '">' +
        '<div class="wf-result-head">' +
        '<span class="wf-step-no">' + escHtml(TF('settings.wf.stepNo', { n: i + 1 }, '第 ' + (i + 1) + ' 步')) + '</span>' +
        '<span class="desc">' + escHtml(st.action) + '</span>' +
        '<span class="' + statusClass + '">' + escHtml(statusText) + '</span>' +
        '</div>';
      if (detail) {
        html += '<pre class="wf-step-output">' + escHtml(detail) + '</pre>';
      }
      html += '</div>';
    }
    box.innerHTML = html;
  }

  function wfRun() {
    if (wfRunning) return;
    if (!wfDraftSource) {
      wfSetHint(T('settings.wf.saveFirstNew', '请先保存工作流再试运行'), 'error');
      toast(T('settings.wf.saveFirstNew', '请先保存工作流再试运行'), true);
      return;
    }
    if (wfDirty) {
      wfSetHint(T('settings.wf.saveFirst', '草稿有未保存修改，请先保存再试运行'), 'error');
      toast(T('settings.wf.saveFirst', '草稿有未保存修改，请先保存再试运行'), true);
      return;
    }
    var saved = wfSavedByName(wfDraftSource);
    if (!saved) {
      wfSetHint(T('settings.wf.saveFirstNew', '请先保存工作流再试运行'), 'error');
      return;
    }
    wfRunId = crypto.randomUUID();
    wfRunning = true;
    wfCancelRequested = false;
    wfLastOutput = '';
    wfSetHint(T('settings.wf.running', '运行中…'), '');
    var pill = $('wfRunPill');
    pill.className = 'pill warn';
    pill.textContent = T('settings.wf.pillRunning', '运行中');
    var outPre = $('wfOutput');
    outPre.textContent = '';
    $('wfResultGroup').hidden = false;
    wfRenderResultSteps({ steps: [] }, saved.steps || []);
    updateWfRunButtons();
    invoke('workflow_run', { runId: wfRunId, name: saved.name })
      .then(function (out) {
        wfRunning = false;
        updateWfRunButtons();
        wfRenderResultSteps(out || { steps: [] }, saved.steps || []);
        if (out && out.cancelled) {
          pill.className = 'pill warn';
          pill.textContent = T('settings.wf.pillCancelled', '已取消');
          wfSetHint(T('settings.wf.cancelRequested', '已取消本次运行；后续步骤未执行'), '');
        } else if (out && out.ok) {
          pill.className = 'pill ok';
          pill.textContent = T('settings.wf.pillOk', '成功');
          wfLastOutput = out.output || '';
          outPre.textContent = wfLastOutput || T('settings.wf.outputEmpty', '（无输出）');
          wfSetHint('', '');
        } else {
          pill.className = 'pill danger';
          var at = out && out.failed_at != null ? out.failed_at + 1 : 0;
          pill.textContent = T('settings.wf.pillFail', '失败') + (at ? ' · ' + TF('settings.wf.stepNo', { n: at }, '第 ' + at + ' 步') : '');
          var failed = null;
          (out && out.steps || []).forEach(function (s) { if (!s.ok) failed = s; });
          var reason = failed ? failed.error : '';
          outPre.textContent = (at ? TF('settings.wf.stepNo', { n: at }, '第 ' + at + ' 步') + ' · ' : '') +
            T('settings.wf.status.fail', '失败') + (reason ? '：' + reason : '');
          wfSetHint(T('settings.wf.runFailed', '试运行失败：') + reason, 'error');
          wfLastOutput = outPre.textContent;
        }
      })
      .catch(function (e) {
        wfRunning = false;
        updateWfRunButtons();
        pill.className = 'pill danger';
        pill.textContent = T('settings.wf.pillFail', '失败');
        outPre.textContent = T('settings.wf.runFailed', '试运行失败：') + e;
        wfLastOutput = outPre.textContent;
        wfSetHint(T('settings.wf.runFailed', '试运行失败：') + e, 'error');
        toast(T('settings.wf.runFailed', '试运行失败：') + e, true);
      });
  }

  function wfCancelRun() {
    if (!wfRunning) return;
    wfCancelRequested = true;
    wfSetHint(T('settings.wf.cancelRequested', '已取消本次运行；后续步骤未执行'), '');
    invoke('workflow_cancel', { runId: wfRunId }).catch(function (e) {
      wfSetHint(String(e), 'error');
    });
  }

  function wfCopyResult() {
    if (!wfLastOutput) {
      toast(T('settings.wf.noResult', '没有可复制的结果'), true);
      return;
    }
    invoke('copy_to_clipboard', { text: wfLastOutput })
      .then(function () { toast(T('settings.wf.copied', '已复制结果')); })
      .catch(function (e) {
        toast(T('settings.wf.copyFailedClip', '复制失败：') + e, true);
      });
  }

  $('wfNewBlank').addEventListener('click', wfStartBlank);
  $('wfNewTemplate').addEventListener('click', wfStartTemplate);
  $('wfSave').addEventListener('click', wfSave);
  $('wfRun').addEventListener('click', wfRun);
  $('wfCancel').addEventListener('click', wfCancelRun);
  $('wfDuplicate').addEventListener('click', wfDuplicate);
  $('wfDelete').addEventListener('click', wfArmDelete);
  $('wfDeleteConfirm').addEventListener('click', wfDelete);
  $('wfDeleteCancel').addEventListener('click', wfCancelDelete);
  $('wfCopyResult').addEventListener('click', wfCopyResult);

  $('wfList').addEventListener('click', function (e) {
    var item = e.target.closest('.wf-item');
    if (!item) return;
    wfOpenSaved(item.dataset.name);
  });

  $('wfName').addEventListener('input', function (e) {
    if (!wfDraft) return;
    wfDraft.name = e.target.value;
    wfMarkDirty(true);
  });
  $('wfTrigger').addEventListener('input', function (e) {
    if (!wfDraft) return;
    wfDraft.trigger = e.target.value;
    wfMarkDirty(true);
  });

  $('wfAddStep').addEventListener('click', function () {
    if (!wfDraft) return;
    var max = wfState.max_steps || 10;
    if (wfDraft.steps.length >= max) return;
    var catalog = wfState.catalog || [];
    var action = catalog.length ? catalog[0].id : 'wf.trim';
    wfDraft.steps.push({ action: action, input: { kind: 'previous' } });
    wfMarkDirty(true);
    renderWfSteps();
  });

  $('wfSteps').addEventListener('input', function (e) {
    if (!wfDraft) return;
    var t = e.target;
    var i = Number(t.dataset.i);
    var k = t.dataset.k;
    var step = wfDraft.steps[i];
    if (!step || !k) return;
    if (k === 'text') {
      step.input = { kind: 'constant', text: t.value };
      wfMarkDirty(true);
    } else if (k === 'action') {
      step.action = t.value;
      wfMarkDirty(true);
    }
  });

  $('wfSteps').addEventListener('change', function (e) {
    if (!wfDraft) return;
    var t = e.target;
    var i = Number(t.dataset.i);
    var k = t.dataset.k;
    var step = wfDraft.steps[i];
    if (!step || !k) return;
    if (k === 'kind') {
      if (i === 0) {
        step.input = { kind: 'constant', text: (step.input && step.input.text) || '' };
      } else if (t.value === 'previous') {
        step.input = { kind: 'previous' };
      } else {
        step.input = { kind: 'constant', text: (step.input && step.input.text) || '' };
      }
      wfMarkDirty(true);
      renderWfSteps();
    } else if (k === 'action') {
      step.action = t.value;
      wfMarkDirty(true);
    } else if (k === 'text') {
      step.input = { kind: 'constant', text: t.value };
      wfMarkDirty(true);
    }
  });

  $('wfSteps').addEventListener('click', function (e) {
    if (!wfDraft) return;
    var btn = e.target.closest('button[data-act]');
    if (!btn) return;
    var i = Number(btn.dataset.i);
    var act = btn.dataset.act;
    var steps = wfDraft.steps;
    if (act === 'up' && i > 0) {
      var tmp = steps[i - 1];
      steps[i - 1] = steps[i];
      steps[i] = tmp;
    } else if (act === 'down' && i < steps.length - 1) {
      var tmp2 = steps[i + 1];
      steps[i + 1] = steps[i];
      steps[i] = tmp2;
    } else if (act === 'remove' && steps.length > 1) {
      steps.splice(i, 1);
      // 删除后首步必须退回常量
      if (steps[0] && steps[0].input && steps[0].input.kind === 'previous') {
        steps[0].input = { kind: 'constant', text: '' };
      }
    } else {
      return;
    }
    wfMarkDirty(true);
    renderWfSteps();
  });

  // 词典加载完再读设置，避免动态文案先渲染成中文
  i18n.ready.then(function () {
    // 先拿平台清单再渲染：工具行/Shell 下拉/终端模式的展示都依赖它
    invoke('platform_info')
      .then(applyPlatformCaps)
      .catch(function (e) {
        console.warn('[settings] platform_info 失败，按全量展示: ' + e);
        applyPlatformCaps({ tools: Object.keys(BUILTIN_TOOLS), shells: [], features: {} });
      })
      .then(function () {
        if (window.eftoOfficialUpdate) window.eftoOfficialUpdate.init();
        loadSettings();
        loadIndex();
        loadFileSearch();
        loadPlugins();
        loadPermissions();
        loadWorkflows();
        // 热键占位符是展示文案，按平台装饰（录入/存储仍是 Tauri 语法）。
        // 三个热键输入框的 id 前缀不同，用一份显式列表而不是 id^="hk" 前缀选择器。
        if (window.eftoI18n && window.eftoI18n.decorateKeys) {
          var dk = window.eftoI18n.decorateKeys;
          var keyInputs = document.querySelectorAll(
            'input[id^="hk"], #uaHotkey, #stHotkey');
          keyInputs.forEach(function (el) {
            if (el.placeholder) el.placeholder = dk(el.placeholder);
          });
        }
      });
  });

  $('permA11yOpen').addEventListener('click', function () {
    // 辅助功能只能手动勾选；打开对应设置页并刷新状态
    invoke('open_permission_settings', { kind: 'accessibility' })
      .then(function () { setTimeout(loadPermissions, 800); })
      .catch(function (e) { toast(String(e), true); });
  });

  $('permScreenOpen').addEventListener('click', function () {
    // 先触发系统权限引导（CGRequestScreenCaptureAccess），再打开设置页兜底
    invoke('request_permission', { kind: 'screen_recording' })
      .then(function () { return invoke('open_permission_settings', { kind: 'screen_recording' }); })
      .then(function () { setTimeout(loadPermissions, 800); })
      .catch(function (e) { toast(String(e), true); });
  });
})();
