// Official update panel. All messages are escaped; network changes require explicit button clicks.
(function () {
  'use strict';
  var I = window.__TAURI_INTERNALS__;
  var api = { caps: { supported: false, notes: [] }, state: null, busy: false };
  window.eftoOfficialUpdate = api;
  function $(id) { return document.getElementById(id); }
  function call(cmd, args) { return I.invoke(cmd, args || {}); }
  function esc(s) { return String(s == null ? '' : s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;').replace(/'/g,'&#39;'); }
  function tr(key, fallback) {
    var i = window.eftoI18n;
    if (i && typeof i.t === 'function') { var v = i.t(key, fallback); return v == null ? fallback : v; }
    return fallback;
  }
  function toast(text, bad) {
    var el = $('toast'); if (!el) return;
    el.textContent = text; el.hidden = false; el.className = 'toast' + (bad ? ' error' : '');
    clearTimeout(api.timer); api.timer = setTimeout(function () { el.hidden = true; }, 4800);
  }
  function chip(label, cmd, attrs) {
    return '<button class="btn ghost" ' + (attrs || '') + ' data-ou-cmd="' + esc(cmd) + '">' + esc(label) + '</button>';
  }
  function render(st) {
    api.state = st;
    var s = $('officialUpdateStatus'), n = $('officialUpdateNotes'), a = $('officialUpdateActions'), p = $('officialUpdatePlan');
    if (!s || !n || !a || !p) return;
    var t = tr('settings.update.current', '当前版本') + ' ' + st.current_version;
    if (st.available && st.available.assets.some(function (x) { return x.kind === "app"; })) t += ' → ' + st.available.version + ' · ' + st.available.tag;
    if (st.last_error) t += ' · ' + st.last_error;
    else if (st.checked_at) t += ' · ' + new Date(st.checked_at * 1000).toLocaleString();
    s.textContent = t;
    n.textContent = (st.availability && st.availability.notes || []).concat(st.available && st.available.notes ? [st.available.notes] : []).join(' · ');
    $('officialUpdateStartup').checked = !!st.check_enabled;
    $('officialUpdateCheck').disabled = api.busy;
    $('officialUpdateStartup').disabled = api.busy;
    a.innerHTML = '';
    if (st.rollback_available) a.insertAdjacentHTML('beforeend', chip(tr('settings.update.rollback', '恢复上一版程序'), 'rollback', 'id="officialUpdateRollBack"'));
    if (st.reboot && st.reboot.deferred) a.insertAdjacentHTML('beforeend', chip(tr('settings.update.discard', '丢弃暂存'), 'discard'));
    if (!st.available || st.reboot) { p.textContent = st.last_result || ''; return; }
    var m = st.available;
    var desc = (m.notes || '').slice(0, 4000);
    p.textContent = desc || tr('settings.update.notesEmpty', '此版本没有附更新说明。');
    a.insertAdjacentHTML('beforeend', chip(tr('settings.update.discard', '丢弃暂存'), 'discard'));
    var parts = [];
    m.assets.forEach(function (x) {
      var staged = (st.staged || []).some(function (z) { return z.asset.name === x.name; });
      if (x.kind === 'app') {
        a.insertAdjacentHTML('beforeend', '<button class="btn ghost" data-ou-app="' + esc(x.name) + '"' + (staged ? ' disabled' : '') + '>' + esc((staged ? tr('settings.update.staged', '已暂存 · ') : '') + tr('settings.update.confirmDownload', '确认下载') + ' ' + x.version + ' · ' + Math.ceil(x.size / 1048576) + ' MB') + '</button>');
      } else {
        parts.push('<div><strong>' + esc(x.id) + ' ' + esc(x.version) + '</strong> · ' + Math.ceil(x.size / 1048576) + ' MB · ' + esc(x.name));
        var preview = (st.plugins || []).filter(function (q) { return q.id === x.id; })[0];
        if (!preview || !preview.eligible || preview.revoked) { parts.push(' · <em>' + esc(tr('settings.update.noReceipt', '未确认来源；仅展示，不自动替换')) + '</em></div>'); return; }
        else {
          parts.push('<div>' + esc(tr('settings.update.grantOld', '当前有效授权')) + ': ' + esc((preview.granted || []).join(', ') || '—') + ' · ' + esc(tr('settings.update.grantNew', '新版声明')) + ': ' + esc(x.permissions.join(', ') || '—') + '</div>');
          if (preview.new_permissions && preview.new_permissions.length) parts.push('<div>' + esc(tr('settings.update.newPerm', '需要新确认')) + ': ' + esc(preview.new_permissions.join(', ')) + '</div>');
        }
        parts.push('<button class="btn ghost" data-ou-plugin="' + esc(x.name) + '"' + (staged ? ' disabled' : '') + '>' + esc(staged ? tr('settings.update.staged', '已暂存') : preview ? tr('settings.update.confirmDownloadShort', '确认下载') : tr('settings.update.downloadOnly', '仅下载核验')) + '</button></div>');
      }
    });
    a.insertAdjacentHTML('beforeend', '<div id="officialUpdatePlugins" style="width:100%">' + parts.join('') + '</div>');
    var ready = (st.staged || []).filter(function (z) { return (st.approved_assets || []).indexOf(z.asset.name) >= 0; });
    if (ready.length) {
      a.insertAdjacentHTML('beforeend', chip(tr('settings.update.applyNow', '立即更新并重启'), 'apply', 'id="officialUpdateApply"'));
      a.insertAdjacentHTML('beforeend', chip(tr('settings.update.nextStart', '下次启动时更新'), 'defer'));
      p.textContent += '\n' + tr('settings.update.scope', '更新前会再次核对大小、摘要与版本。程序可恢复，设置、凭据、历史和插件数据不回滚。') + ' ' + st.staged.map(function (z) { return z.path; }).join(' · ');
    }
  }
  function load() {
    if (!I || !api.caps.supported) return Promise.resolve();
    return call('official_update_state').then(render).catch(function (e) { toast(String(e), true); });
  }
  api.init = function () {
    var c = $('officialUpdateCheck'), startup = $('officialUpdateStartup'), actions = $('officialUpdateActions');
    if (!c || !startup || !actions) return;
    c.addEventListener('click', function () {
      if (api.busy) return; api.busy = true; c.disabled = true;
      toast(tr('settings.update.checking', '正在核验官方 Release…'));
      call('official_update_check', { automatic: false }).then(render).catch(function (e) { toast(String(e), true); })
        .then(function () { api.busy = false; load(); });
    });
    startup.addEventListener('change', function () {
      if (api.busy) return; api.busy = true; startup.disabled = true;
      call('set_settings', { patch: { official_update_check: startup.checked } }).catch(function (e) { toast(String(e), true); })
        .then(function () { api.busy = false; startup.disabled = false; load(); });
    });
    actions.addEventListener('click', function (ev) {
      var app = ev.target.closest('[data-ou-app]'), plugin = ev.target.closest('[data-ou-plugin]'), cmd = ev.target.closest('[data-ou-cmd]');
      if (!app && !plugin && !cmd) return;
      if (api.busy) return; api.busy = true; load();
      var st = api.state || {};
      if (app) {
        call('official_update_download', { name: app.getAttribute('data-ou-app') }).then(load).catch(function (e) { toast(String(e), true); })
          .then(function () { api.busy = false; load(); }); return;
      }
      if (plugin) {
        var name = plugin.getAttribute('data-ou-plugin');
        var a = (st.available.assets || []).filter(function (x) { return x.name === name; })[0];
        if (!a) return;
        var preview = (st.plugins || []).filter(function (q) { return q.id === a.id; })[0];
        // Explicit confirmation of the shown new scope overrides prior narrow grants for this new digest.
        // It never applies to an unrelated installed copy. Cancel rejects immediately.
        var perms = null;
        if (preview && window.confirm(tr('settings.update.confirmPermissions', '请确认只把新版本声明的以下权限授予该插件（不会提升管理员或放宽操作系统权限）：\n') + (a.permissions.join(', ') || '—'))) perms = a.permissions;
        else { toast(tr('settings.update.cancelPermissions', '未确认权限，已保留旧版本。'), true); api.busy = false; load(); return; }
        call('official_update_download', { name: name, permissions: perms }).then(function () { toast(tr('settings.update.stagedOk', '已核验并暂存，尚未安装。')); load(); })
          .catch(function (e) { toast(String(e), true); }).then(function () { api.busy = false; load(); }); return;
      }
      var action = cmd.getAttribute('data-ou-cmd');
      var fn = action === 'discard' ? call('official_update_discard') : action === 'apply' || action === 'defer' ? call('official_update_apply', { defer: action === 'defer' }) : action === 'rollback' ? call('official_update_rollback') : Promise.resolve(null);
      fn.then(function () {
        if (action === 'apply' || action === 'rollback') toast(tr('settings.update.restarting', '正在停止已加载插件与程序，准备切换…'));
        load(); api.busy = false;
      }).catch(function (e) { toast(String(e), true); api.busy = false; load(); });
    });
    if (I && I.transformCallback) {
      ['official-update:open', 'official-update:changed'].forEach(function (event) {
        var cb = I.transformCallback(function (ev) {
          if (event === 'official-update:open') {
            var b = document.querySelector('.nav-item[data-page="about"]'); if (b) b.click();
          }
          load();
        }, false);
        call('plugin:event|listen', { event: event, target: { kind: 'Any' }, handler: cb }).catch(function () {});
      });
    }
    load();
  };
})();
