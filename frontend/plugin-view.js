// 插件声明式视图（列表 / 表单）：共享窗口的渲染与键盘交互。
//
// 安全约定：所有来自插件的文本一律用 textContent 写入，**绝不拼 innerHTML**；
// 恶意标签（<img onerror=...> 之类）只会按文字显示。
//
// 键盘：方向键在列表项间移动、Enter 确认、Esc 取消、Tab 在表单字段间移动并在末尾回到第一个；
// 输入法组合期间（isComposing / keyCode 229）Enter 不提交。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var titleEl = document.getElementById('pvTitle');
  var listEl = document.getElementById('pvList');
  var formEl = document.getElementById('pvForm');
  var emptyEl = document.getElementById('pvEmpty');
  var hintEl = document.getElementById('pvHint');
  var errEl = document.getElementById('pvError');
  var btnOk = document.getElementById('pvOk');
  var btnCancel = document.getElementById('pvCancel');

  var request = null; // { request_id, spec }
  var activeIndex = 0; // 列表选中项
  var composing = false;

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error('Tauri IPC 未就绪'));
    }
    return I.invoke(cmd, payload || {});
  }

  function listen(name, handler) {
    if (!I || !I.transformCallback) return;
    var cb = I.transformCallback(function (ev) {
      var p = ev && ev.payload;
      if (typeof p === 'string') { try { p = JSON.parse(p); } catch (e) { /* 原样 */ } }
      handler(p);
    }, false);
    invoke('plugin:event|listen', { event: name, target: { kind: 'Any' }, handler: cb }).catch(function () {});
  }

  function t(key, fallback) {
    if (window.eftoI18n && typeof window.eftoI18n.t === 'function') {
      var v = window.eftoI18n.t(key, fallback);
      if (v && v !== key) return v;
    }
    return fallback || key;
  }

  function showError(msg) {
    errEl.textContent = msg || '';
    errEl.hidden = !msg;
  }

  function render(data) {
    if (!data) return;
    request = { request_id: data.request_id, spec: data.spec };
    activeIndex = 0;
    showError('');
    var spec = data.spec || {};
    titleEl.textContent = spec.title || t('pv.title', '插件视图');
    listEl.textContent = '';
    formEl.textContent = '';
    listEl.hidden = true;
    formEl.hidden = true;
    emptyEl.hidden = true;
    if (spec.kind === 'list') {
      renderList(spec);
    } else if (spec.kind === 'form') {
      renderForm(spec);
    }
  }

  function renderList(spec) {
    listEl.hidden = false;
    (spec.items || []).forEach(function (it, i) {
      var li = document.createElement('li');
      li.className = 'pv-item';
      li.dataset.index = String(i);
      var ttl = document.createElement('div');
      ttl.className = 'pv-item-title';
      // 纯文本：插件给的内容只当文字显示
      ttl.textContent = it.title;
      li.appendChild(ttl);
      if (it.subtitle) {
        var sub = document.createElement('div');
        sub.className = 'pv-item-sub';
        sub.textContent = it.subtitle;
        li.appendChild(sub);
      }
      li.addEventListener('click', function () {
        activeIndex = i;
        paintListActive();
      });
      li.addEventListener('dblclick', function () {
        activeIndex = i;
        paintListActive();
        submitCurrent();
      });
      listEl.appendChild(li);
    });
    paintListActive();
    hintEl.textContent = t('pv.listHint', '↑↓ 选择 · Enter 确认 · Esc 取消');
  }

  function paintListActive() {
    var nodes = listEl.children;
    for (var i = 0; i < nodes.length; i++) {
      if (i === activeIndex) nodes[i].classList.add('active');
      else nodes[i].classList.remove('active');
    }
  }

  function renderForm(spec) {
    formEl.hidden = false;
    (spec.fields || []).forEach(function (f) {
      var row = document.createElement('div');
      row.className = 'pv-field';
      var label = document.createElement('label');
      label.className = 'pv-field-label';
      label.textContent = f.label + (f.required ? ' *' : '');
      row.appendChild(label);
      var input;
      if (f.type === 'boolean') {
        input = document.createElement('input');
        input.type = 'checkbox';
        input.className = 'pv-checkbox';
        if (typeof f.default === 'boolean') input.checked = f.default;
      } else if (f.type === 'radio') {
        input = document.createElement('select');
        input.className = 'pv-select';
        (f.options || []).forEach(function (o) {
          var opt = document.createElement('option');
          opt.value = o.value;
          opt.textContent = o.label;
          input.appendChild(opt);
        });
        if (f.default != null) input.value = String(f.default);
      } else {
        input = document.createElement('input');
        input.type = 'text';
        input.className = 'pv-input';
        if (f.default != null) input.value = String(f.default);
      }
      input.dataset.fieldId = f.id;
      input.dataset.fieldType = f.type;
      row.appendChild(input);
      formEl.appendChild(row);
    });
    hintEl.textContent = t('pv.formHint', 'Tab 切换字段 · Enter 确认 · Esc 取消');
  }

  function collectForm() {
    var spec = request && request.spec;
    var values = {};
    (spec.fields || []).forEach(function (f) {
      var el = formEl.querySelector('[data-field-id="' + cssEscape(f.id) + '"]');
      if (!el) return;
      if (f.type === 'boolean') values[f.id] = !!el.checked;
      else values[f.id] = String(el.value);
    });
    return values;
  }

  function cssEscape(s) {
    return String(s).replace(/["\\]/g, '\\$&');
  }

  // render 事件使用 request_id，Tauri 命令参数默认使用 camelCase。
  function settle(cancel) {
    var current = request;
    if (!current || current.busy) return;
    var args = { requestId: current.request_id };
    if (!cancel) {
      var spec = current.spec;
      args.value = spec.kind === 'list' ? (spec.items[activeIndex] || {}).id : collectForm();
    }
    current.busy = true;
    invoke(cancel ? 'plugin_view_cancel' : 'plugin_view_submit', args)
      .then(function () {
        if (request === current) request = null;
      })
      .catch(function (e) {
        if (request !== current) return;
        current.busy = false;
        showError(String(e));
      });
  }

  function submitCurrent() { settle(false); }
  function cancelCurrent() { settle(true); }

  btnOk.addEventListener('click', submitCurrent);
  btnCancel.addEventListener('click', cancelCurrent);

  document.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      e.preventDefault();
      cancelCurrent();
      return;
    }
    if (e.key === 'Enter' && !e.ctrlKey) {
      // 输入法组合中或刚上屏：Enter 用于确认组合，不能当提交
      if (composing || e.isComposing || e.keyCode === 229) return;
      var tag = (e.target && e.target.tagName) || '';
      if (tag === 'TEXTAREA' || e.target === btnCancel) return;
      e.preventDefault();
      submitCurrent();
      return;
    }
    if (!request || !request.spec || request.spec.kind !== 'list') return;
    var items = request.spec.items || [];
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeIndex = Math.min(items.length - 1, activeIndex + 1);
      paintListActive();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIndex = Math.max(0, activeIndex - 1);
      paintListActive();
    } else if (e.key === 'Tab') {
      // 列表里 Tab 在项间移动
      e.preventDefault();
      activeIndex = e.shiftKey
        ? Math.max(0, activeIndex - 1)
        : Math.min(items.length - 1, activeIndex + 1);
      paintListActive();
    }
  });

  document.addEventListener('compositionstart', function () { composing = true; });
  document.addEventListener('compositionend', function () { composing = false; });

  listen('plugin-view:render', render);

  // 就绪握手：先拉当前请求，再通知宿主补发排队指令
  invoke('plugin_view_data')
    .then(function (data) {
      if (data) render(data);
      invoke('plugin_view_ready').catch(function () {});
    })
    .catch(function () {
      invoke('plugin_view_ready').catch(function () {});
    });
})();
