// efto 系统状态：窗口可见时按秒拉一次快照，隐藏即停表。
//
// 所有「读不到」都由宿主给明确原因（`Reading` 的 state），这里只负责显示，
// 不把缺失值渲染成 0。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var gridEl = document.getElementById('grid');
  var updatedEl = document.getElementById('updated');
  var pauseEl = document.getElementById('pause');
  var closeEl = document.getElementById('close');
  var stateNoteEl = document.getElementById('state-note');

  var cpuBar = document.getElementById('cpu-bar');
  var cpuValue = document.getElementById('cpu-value');
  var cpuCoresEl = document.getElementById('cpu-cores');
  var cpuCoreGrid = document.getElementById('cpu-cores-grid');

  var memBar = document.getElementById('mem-bar');
  var memValue = document.getElementById('mem-value');
  var memDetail = document.getElementById('mem-detail');

  var batBar = document.getElementById('bat-bar');
  var batValue = document.getElementById('bat-value');
  var batDetail = document.getElementById('bat-detail');

  var gpuBar = document.getElementById('gpu-bar');
  var gpuValue = document.getElementById('gpu-value');
  var gpuList = document.getElementById('gpu-list');

  var netList = document.getElementById('net-list');
  var netRoute = document.getElementById('net-route');

  var diskList = document.getElementById('disk-list');
  var procList = document.getElementById('proc-list');
  var tabCpu = document.getElementById('tab-cpu');
  var tabMem = document.getElementById('tab-mem');

  var INTERVAL = 1000;
  var state = {
    timer: null,
    paused: false,
    procMode: 'cpu',
    latest: null,
    stopped: false,
  };

  function invoke(cmd, args) {
    if (!I || typeof I.invoke !== 'function') return Promise.reject(new Error('no tauri'));
    return I.invoke(cmd, args || {});
  }

  function t(key, vars) {
    if (window.eftoI18n && typeof window.eftoI18n.tf === 'function') {
      return window.eftoI18n.tf(key, vars || {});
    }
    return key;
  }

  function el(tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    return node;
  }

  // ---- 读数解包 ---------------------------------------------------------

  // Reading 是 { state: 'ok' | 'sampling' | 'not_applicable' | 'unavailable', value?, reason? }
  function readValue(reading) {
    return reading && reading.state === 'ok' ? reading.value : null;
  }

  function reasonText(reading) {
    if (!reading) return '';
    if (reading.state === 'sampling') return t('sysstat.sampling');
    if (reading.state === 'not_applicable') return reading.reason || t('sysstat.notApplicable');
    if (reading.state === 'unavailable') return reading.reason || t('sysstat.unavailable');
    return '';
  }

  function setBar(bar, percent) {
    if (percent == null) {
      bar.firstElementChild.style.width = '0%';
      bar.className = 'bar';
      return;
    }
    bar.firstElementChild.style.width = Math.max(0, Math.min(100, percent)) + '%';
    bar.className = 'bar' + (percent >= 90 ? ' is-crit' : percent >= 75 ? ' is-warn' : '');
  }

  function humanBytes(bytes) {
    if (bytes == null) return '—';
    var units = ['B', 'KB', 'MB', 'GB', 'TB'];
    if (bytes < 1024) return bytes + ' B';
    var v = bytes;
    var u = 0;
    while (v >= 1024 && u < units.length - 1) {
      v /= 1024;
      u += 1;
    }
    return (v >= 10 || u === 0 ? Math.round(v) : v.toFixed(1)) + ' ' + units[u];
  }

  function humanMinutes(minutes) {
    if (minutes == null) return '';
    if (minutes >= 60) {
      var m = minutes % 60;
      return Math.floor(minutes / 60) + ' 小时 ' + (m < 10 ? '0' + m : m) + ' 分';
    }
    return minutes + ' 分';
  }

  function fillUnavailable(node, text) {
    node.textContent = '';
    if (!text) return;
    node.appendChild(el('li', 'unavailable', text));
  }

  // ---- 各卡片渲染 -------------------------------------------------------

  function paintCpu(snap) {
    var total = snap.cpu_cores_total || 0;
    cpuCoresEl.textContent = total ? t('sysstat.coreCount', { n: total }) : '';
    var v = readValue(snap.cpu_percent);
    cpuValue.textContent = v == null ? reasonText(snap.cpu_percent) || '—' : v.toFixed(1) + '%';
    if (v == null) cpuValue.classList.add('is-text');
    else cpuValue.classList.remove('is-text');
    setBar(cpuBar, v);

    var cores = readValue(snap.cpu_cores) || [];
    cpuCoreGrid.textContent = '';
    cores.forEach(function (pct) {
      var cell = el('div', 'core' + (pct >= 90 ? ' is-crit' : pct >= 75 ? ' is-warn' : ''));
      var fill = el('i');
      fill.style.width = Math.max(0, Math.min(100, pct)) + '%';
      cell.appendChild(fill);
      cpuCoreGrid.appendChild(cell);
    });
    if (!cores.length) {
      var why = reasonText(snap.cpu_cores);
      if (why) cpuCoreGrid.appendChild(el('div', 'unavailable', why));
    }
  }

  function paintMemory(snap) {
    var used = readValue(snap.memory_used_bytes);
    var total = readValue(snap.memory_total_bytes);
    if (used == null || total == null) {
      memValue.textContent = reasonText(snap.memory_used_bytes) || '—';
      memDetail.textContent = '';
      setBar(memBar, null);
      return;
    }
    var pct = total > 0 ? (used / total) * 100 : null;
    memValue.textContent = pct == null ? '—' : pct.toFixed(0) + '%';
    memDetail.textContent = humanBytes(used) + ' / ' + humanBytes(total);
    setBar(memBar, pct);
  }

  function paintBattery(snap) {
    var b = readValue(snap.battery);
    if (!b) {
      batValue.textContent = reasonText(snap.battery) || '—';
      batDetail.textContent = '';
      setBar(batBar, null);
      return;
    }
    batValue.textContent = b.percent + '%';
    // 电池低于 20% 且没在充电才标红
    var pct = b.state === 'charging' || b.state === 'full' ? null : b.percent;
    setBar(batBar, pct);
    var parts = [t('sysstat.battery.' + b.state) || b.state];
    if (b.minutes_left != null && b.state === 'discharging') {
      parts.push(t('sysstat.remaining', { time: humanMinutes(b.minutes_left) }));
    }
    batDetail.textContent = parts.filter(Boolean).join(' · ');
  }

  function paintGpu(snap) {
    var v = readValue(snap.gpu_utilization);
    gpuValue.textContent = v == null ? reasonText(snap.gpu_utilization) || '—' : v.toFixed(1) + '%';
    setBar(gpuBar, v);

    var list = readValue(snap.gpus);
    gpuList.textContent = '';
    if (!list) {
      fillUnavailable(gpuList, reasonText(snap.gpus));
      return;
    }
    list.forEach(function (g) {
      var li = el('li');
      var name = el('span', 'name', g.name);
      li.appendChild(name);
      li.appendChild(el('span', 'num', g.vram_bytes ? humanBytes(g.vram_bytes) : ''));
      gpuList.appendChild(li);
    });
  }

  function paintNetwork(snap) {
    var net = readValue(snap.network);
    netRoute.textContent = '';
    netList.textContent = '';
    if (!net) {
      netRoute.className = 'tag';
      fillUnavailable(netList, reasonText(snap.network));
      return;
    }
    netRoute.textContent = net.has_default_route
      ? t('sysstat.routeOn')
      : t('sysstat.routeOff');
    netRoute.className = 'tag ' + (net.has_default_route ? 'is-on' : 'is-off');

    net.interfaces.forEach(function (iface) {
      var li = el('li');
      var name = el('span', 'name', iface.name);
      var kind = t('sysstat.net.' + iface.kind);
      if (kind && kind.indexOf('sysstat.') !== 0) name.appendChild(el('small', null, kind));
      if (iface.ssid) name.appendChild(el('small', null, iface.ssid));
      li.appendChild(name);
      var addr = (iface.addresses || []).join(' ');
      li.appendChild(el('span', 'num', addr || (iface.up ? '' : t('sysstat.down'))));
      netList.appendChild(li);
    });
  }

  function paintDisks(snap) {
    var list = readValue(snap.disks);
    diskList.textContent = '';
    if (!list) {
      fillUnavailable(diskList, reasonText(snap.disks));
      return;
    }
    list.forEach(function (d) {
      var li = el('li');
      var used = d.total_bytes - d.free_bytes;
      var pct = d.total_bytes > 0 ? (used / d.total_bytes) * 100 : null;
      var label = d.label ? d.label + ' (' + d.mount + ')' : d.mount;
      li.appendChild(el('span', 'name', label));
      li.appendChild(
        el(
          'span',
          'num',
          humanBytes(used) + ' / ' + humanBytes(d.total_bytes) + (pct == null ? '' : ' · ' + pct.toFixed(0) + '%')
        )
      );
      diskList.appendChild(li);
    });
  }

  function paintProcesses(snap) {
    var reading = state.procMode === 'cpu' ? snap.processes_cpu : snap.processes_mem;
    var list = readValue(reading);
    procList.textContent = '';
    if (!list) {
      fillUnavailable(procList, reasonText(reading));
      return;
    }
    list.forEach(function (p) {
      var li = el('li');
      var name = el('span', 'name', p.name);
      name.appendChild(el('small', null, 'pid ' + p.pid));
      li.appendChild(name);
      li.appendChild(
        el(
          'span',
          'num',
          state.procMode === 'cpu'
            ? (p.cpu_percent != null ? p.cpu_percent.toFixed(1) + '%' : '')
            : humanBytes(p.memory_bytes)
        )
      );
      procList.appendChild(li);
    });
  }

  function paint(snap) {
    if (!snap) return;
    state.latest = snap;
    paintCpu(snap);
    paintMemory(snap);
    paintBattery(snap);
    paintGpu(snap);
    paintNetwork(snap);
    paintDisks(snap);
    paintProcesses(snap);
    if (snap.sampled_at_ms) {
      var d = new Date(snap.sampled_at_ms);
      updatedEl.textContent = t('sysstat.updated', {
        time: d.toLocaleTimeString(undefined, { hour12: false }),
      });
    }
    stateNoteEl.textContent = state.paused ? t('sysstat.paused') : t('sysstat.autoRefresh');
  }

  // ---- 采集循环 ---------------------------------------------------------

  function stop() {
    if (state.timer) {
      clearInterval(state.timer);
      state.timer = null;
    }
  }

  function tick() {
    if (state.paused || state.stopped) return;
    // 窗口被隐藏 / 最小化时不采样：采集本身不贵，但没有理由为看不见的界面耗电
    if (document.hidden) return;
    invoke('sysstat_snapshot')
      .then(paint)
      .catch(function (e) {
        state.stopped = true;
        stop();
        stateNoteEl.textContent = t('sysstat.stopped', { error: String(e) });
      });
  }

  function start() {
    stop();
    state.stopped = false;
    tick();
    state.timer = setInterval(tick, INTERVAL);
  }

  function setPaused(paused) {
    state.paused = paused;
    pauseEl.textContent = paused ? t('sysstat.resume') : t('sysstat.pause');
    if (paused) {
      stop();
      stateNoteEl.textContent = t('sysstat.paused');
    } else {
      start();
    }
  }

  pauseEl.addEventListener('click', function () {
    setPaused(!state.paused);
  });

  closeEl.addEventListener('click', function () {
    stop();
    invoke('hide_sysstat').catch(function () {});
  });

  document.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      stop();
      invoke('hide_sysstat').catch(function () {});
    }
  });

  if (tabCpu && tabMem) {
    [tabCpu, tabMem].forEach(function (btn) {
      btn.addEventListener('click', function () {
        state.procMode = btn.getAttribute('data-mode');
        tabCpu.classList.toggle('is-on', state.procMode === 'cpu');
        tabMem.classList.toggle('is-on', state.procMode === 'mem');
        if (state.latest) paintProcesses(state.latest);
      });
    });
  }

  // 窗口从隐藏切回可见时重启采集；隐藏时停表
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) {
      stop();
    } else if (!state.paused) {
      start();
    }
  });

  // 宿主每次 show 都会发 `sysstat:show`：重开窗口时重新开始采样。
// Tauri v2 的事件订阅要先 transformCallback 再把句柄交给 plugin:event|listen，
// 不能写成 I.event.listen（那个属性不存在，会在启动阶段直接抛错）。
function listen(name, handler) {
    if (!I || !I.transformCallback) return;
    var cb = I.transformCallback(function (ev) {
      var p = ev && ev.payload;
      if (typeof p === 'string') {
        try {
          p = JSON.parse(p);
        } catch (e) {
          /* 原样 */
        }
      }
      handler(p);
    }, false);
    invoke('plugin:event|listen', {
      event: name,
      target: { kind: 'Any' },
      handler: cb
    });
  }

  listen('sysstat:show', function () {
    if (!state.paused) start();
  });

  start();
})();