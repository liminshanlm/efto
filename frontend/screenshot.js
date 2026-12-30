// 截图选区覆盖层。窗口已经被后端铺满整个虚拟桌面（所有显示器），
// 页面负责：显示整屏图、画遮罩与选区、Snipaste 风格的标注（矩形/椭圆/
// 箭头/画笔/荧光笔/马赛克/文字/橡皮/直线/序号 + 撤销重做）、把"选区画面 + 标注"
// 合成为 PNG data URL 交回后端。
(function () {
  'use strict';

  var I = window.__TAURI_INTERNALS__;
  var geom = window.ShotGeom;
  var i18n = window.eftoI18n || {
    t: function (key, fb) { return fb != null ? fb : key; },
    tf: function (key, vars, fb) { return fb != null ? fb : key; },
    ready: Promise.resolve(),
    apply: function () {}
  };
  function T(key, fb) { return i18n.t(key, fb); }
  function TF(key, vars, fb) { return i18n.tf(key, vars, fb); }
  var bg = document.getElementById('bg');
  // 三层画布：#mask 压暗与选框、#annot 已提交标注、#live 临时形状/高亮。
  // 最上层 #live 统一接收指针事件。
  var canvas = document.getElementById('live');
  var liveCtx = canvas.getContext('2d');
  var maskCanvas = document.getElementById('mask');
  var ctx = maskCanvas.getContext('2d');
  var annotCanvas = document.getElementById('annot');
  var annotCtx = annotCanvas.getContext('2d');
  var bar = document.getElementById('bar');
  var hint = document.getElementById('hint');
  var errorEl = document.getElementById('error');
  var palette = document.getElementById('palette');
  var textInput = document.getElementById('text-input');
  var colorDot = document.getElementById('color-dot');
  var widthDot = document.getElementById('width-dot');
  var btnColor = document.getElementById('btn-color');
  var btnWidth = document.getElementById('btn-width');
  var btnUndo = document.getElementById('btn-undo');
  var btnRedo = document.getElementById('btn-redo');
  var btnLong = document.getElementById('btn-long');

  // 整屏图是物理像素；页面是 CSS 像素。scale = 物理 / CSS。
  var shotW = 0;
  var shotH = 0;
  // 覆盖层窗口在截图坐标系里的偏移与跨度（物理像素）——macOS 窗口会被菜单栏
  // 下推、跨屏摆放也未必对齐图原点，选区换算一律以这四个值为准
  var offX = 0, offY = 0, viewW = 0, viewH = 0;
  var workAreas = [];
  var scale = 1;
  var dpr = window.devicePixelRatio || 1;

  // 选区用 CSS 像素保存（便于绘制），提交时再换算
  var sel = null;
  var dragging = false;
  var anchor = null;
  // 纯点击（没拖出选区）时恢复上一个选区，双击复制才能工作
  var selBeforeDrag = null;
  // 选区内拖动整体移动：记住拖动起点时的选区与标注，移动量与边界夹紧后再套用
  var moving = false;
  var moveStarted = false;
  var moveAnchor = null;
  var moveSel = null;
  var moveShapes = null;
  // 八向缩放手柄：四个角 + 四条边中点，拖左/上边会改原点并平移标注
  var resizing = false;
  var resizeStarted = false;
  var resizeEdge = null; // 'nw'|'n'|'ne'|'e'|'se'|'s'|'sw'|'w'
  var resizeSel = null;
  var resizeStart = null;
  var resizeShapes = null;
  var RESIZE_GRIP = 6; // 手柄命中半径（CSS px）：框线只有 1px，得放宽才好点中
  var MIN_SEL = 3; // 与 insideSel 的判定下限一致，缩到更小就没法再移动/双击了
  // 长截图状态：模式标志、已拼接行数、进度轮询定时器
  var longMode = false;
  var longRows = 0;
  var longTimer = null;

  // ---------- 标注状态 ----------
  var tool = null; // null | rect|ellipse|arrow|pen|marker|mosaic|text|eraser|line|number
  var color = '#ff4d4f';
  var WIDTHS = [2, 4, 8];
  var TEXT_SIZES = [14, 18, 26];
  var widthIdx = 0;
  var shapes = []; // 已提交的标注（CSS 像素坐标）
  var cur = null; // 拖拽中的标注
  var undoStack = [];
  var redoStack = [];
  var erasing = false;
  var eraserSnap = null;
  var textEditing = null; // { kind, x, y, size[, cx, cy, editIndex] }
  var numberCounter = 1; // 下一次自动编号
  var bgVersion = 0; // 底图几何版本：窗口/选区变化时递增，用于马赛克 tile 缓存失效
  var mosaicCache = new Map();
  var detectRect = null; // 窗口/控件识别高亮框（CSS 像素）
  var detectKind = ''; // 'window' | 'element'
  var detectMode = 'window'; // 设置里的 shot_detect_mode：off | window | smart
  var detectInFlight = false;
  var detectLastAt = -Infinity;
  var detectLatest = null, detectTimer = null, detectEpoch = 0;
  var detectPending = null; // pointerdown 命中高亮目标后的待定单击选中 { p0, rect }
  var detectNotice = ''; // 降级提示文案（3 秒后清空）
  var detectNoticeTimer = null;
  // 分层脏标记与 rAF 合并
  var dirtyMask = false, dirtyAnnot = false, dirtyLiveAll = false, dirtyLive = false;
  var frameQueued = false;
  var lastLiveBBox = null;
  var lastDirtyRatio = 1;
  var shotPerf = false;
  try { shotPerf = window.localStorage.getItem('eftoShotPerf') === '1'; } catch (e) {
    shotPerf = false;
  }
  var perfStats = { frames: 0, total: 0, max: 0, ratio: 0 };

  var COLORS = ['#ff4d4f', '#ffa940', '#ffe24a', '#73d13d', '#78a2ff', '#b37feb', '#ffffff', '#1c1c1c'];

  function invoke(cmd, payload) {
    if (!I || typeof I.invoke !== 'function') {
      return Promise.reject(new Error(T('shot.err.ipc')));
    }
    return I.invoke(cmd, payload || {});
  }

  function showError(msg) {
    errorEl.textContent = String(msg);
    errorEl.style.display = 'block';
  }

  function layoutBg() {
    if (!scale) return;
    // 整图按 scale 缩放后，窗口 (0,0) 对应图内 (offX, offY)：背景整体平移
    bg.style.position = 'absolute';
    bg.style.inset = 'auto';
    bg.style.left = (-offX / scale) + 'px';
    bg.style.top = (-offY / scale) + 'px';
    bg.style.width = (shotW / scale) + 'px';
    bg.style.height = (shotH / scale) + 'px';
    bg.style.objectFit = 'fill';
  }

  function resize() {
    dpr = window.devicePixelRatio || 1;
    var cw = Math.round(window.innerWidth * dpr);
    var ch = Math.round(window.innerHeight * dpr);
    if (maskCanvas.width !== cw || maskCanvas.height !== ch) {
      maskCanvas.width = cw;
      maskCanvas.height = ch;
      annotCanvas.width = cw;
      annotCanvas.height = ch;
      canvas.width = cw;
      canvas.height = ch;
    }
    bgVersion++;
    scale = viewW && window.innerWidth ? viewW / window.innerWidth : 1;
    if (bar.style.display === 'flex' && !longMode) placeBar();
    layoutBg();
    draw();
  }

  function selLabel() {
    if (longMode) return TF('shot.stitched', { px: longRows });
    return Math.round(sel.w * scale) + ' × ' + Math.round(sel.h * scale);
  }

  // ---------- 分层渲染与脏矩形 ----------

  function clearLayer(c, g) {
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, c.width, c.height);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  // 马赛克按形状缓存降采样 tile（点击形状坐标 + 块大小 + 底图版本做 key），
  // LRU 上限 32；底图几何变化或形状删除时随之失效。
  function mosaicTile(s) {
    var sw = Math.max(1, s.w * scale);
    var sh = Math.max(1, s.h * scale);
    var tw = Math.max(1, Math.round(sw / 10));
    var th = Math.max(1, Math.round(sh / 10));
    var key = s.x + ',' + s.y + ',' + s.w + ',' + s.h + ',10,' + bgVersion;
    var hit = mosaicCache.get(key);
    if (hit) {
      mosaicCache.delete(key);
      mosaicCache.set(key, hit);
      return hit;
    }
    var c = document.createElement('canvas');
    c.width = tw;
    c.height = th;
    var mg = c.getContext('2d');
    mg.drawImage(bg, s.x * scale + offX, s.y * scale + offY, sw, sh, 0, 0, tw, th);
    mosaicCache.set(key, c);
    while (mosaicCache.size > 32) {
      var oldest = mosaicCache.keys().next().value;
      mosaicCache.delete(oldest);
    }
    return c;
  }

  function pruneMosaicCache() {
    if (!mosaicCache.size) return;
    var keep = new Set();
    function addKey(s) {
      if (s && s.t === 'mosaic') {
        keep.add(s.x + ',' + s.y + ',' + s.w + ',' + s.h + ',10,' + bgVersion);
      }
    }
    for (var i = 0; i < shapes.length; i++) addKey(shapes[i]);
    addKey(cur);
    var dead = [];
    mosaicCache.forEach(function (_, k) { if (!keep.has(k)) dead.push(k); });
    for (var j = 0; j < dead.length; j++) mosaicCache.delete(dead[j]);
  }

  function paintMask() {
    clearLayer(maskCanvas, ctx);
    // 未选区域压暗，选区保持原图亮度
    ctx.fillStyle = 'rgba(0, 0, 0, .45)';
    ctx.fillRect(0, 0, window.innerWidth, window.innerHeight);
    if (!sel || sel.w < 1 || sel.h < 1) return;
    // 长图模式只更新进度文字，选框保持用户拖出来的原样
    ctx.clearRect(sel.x, sel.y, sel.w, sel.h);

    ctx.strokeStyle = '#78a2ff';
    ctx.lineWidth = 1;
    ctx.strokeRect(sel.x + .5, sel.y + .5, sel.w - 1, sel.h - 1);

    // 八向缩放手柄：四角 + 四边中点；长图模式选区固定，不显示
    if (!longMode && sel.w >= MIN_SEL && sel.h >= MIN_SEL) {
      var hx = sel.x, hy = sel.y, hr = sel.x + sel.w, hb = sel.y + sel.h;
      var hmx = sel.x + sel.w / 2, hmy = sel.y + sel.h / 2;
      var pts = [
        [hx, hy], [hmx, hy], [hr, hy], [hr, hmy],
        [hr, hb], [hmx, hb], [hx, hb], [hx, hmy]
      ];
      ctx.fillStyle = '#ffffff';
      ctx.strokeStyle = '#78a2ff';
      ctx.lineWidth = 1.5;
      for (var hi = 0; hi < pts.length; hi++) {
        ctx.fillRect(pts[hi][0] - 3.5, pts[hi][1] - 3.5, 7, 7);
        ctx.strokeRect(pts[hi][0] - 3.5, pts[hi][1] - 3.5, 7, 7);
      }
    }

    var label = selLabel();
    ctx.font = '12px "Segoe UI", "Microsoft YaHei", sans-serif';
    var tw = ctx.measureText(label).width + 12;
    var lx = Math.min(sel.x, window.innerWidth - tw - 4);
    var ly = sel.y - 22 >= 4 ? sel.y - 22 : sel.y + 4;
    ctx.fillStyle = 'rgba(17, 19, 26, .92)';
    ctx.fillRect(lx, ly, tw, 18);
    ctx.fillStyle = '#eef1f7';
    ctx.fillText(label, lx + 6, ly + 13);
  }

  function drawShapeList(g, list) {
    if (!sel) return;
    g.save();
    g.beginPath();
    g.rect(sel.x, sel.y, sel.w, sel.h);
    g.clip();
    for (var i = 0; i < list.length; i++) paintShape(g, list[i]);
    g.restore();
  }

  function paintAnnotations() {
    clearLayer(annotCanvas, annotCtx);
    if (!sel || longMode) return;
    pruneMosaicCache();
    drawShapeList(annotCtx, shapes);
  }

  function liveCurrentBBox() {
    if (longMode) return null;
    var b = null;
    if (sel && cur) b = geom.unionRect(b, shapeBBox(cur));
    if (detectRect) b = geom.unionRect(b, detectRect);
    return b;
  }

  function paintLiveAll() {
    clearLayer(canvas, liveCtx);
    if (longMode) {
      lastLiveBBox = null;
      lastDirtyRatio = 1;
      return;
    }
    if (sel) {
      drawShapeList(liveCtx, shapes);
      if (cur) drawShapeList(liveCtx, [cur]);
    }
    if (detectRect) drawDetectHighlight(liveCtx, detectRect);
    lastLiveBBox = liveCurrentBBox();
    lastDirtyRatio = 1;
  }

  function paintLiveDirty() {
    if (longMode) {
      clearLayer(canvas, liveCtx);
      lastLiveBBox = null;
      return;
    }
    var next = liveCurrentBBox();
    var rect = geom.unionRect(lastLiveBBox, next);
    if (!rect) {
      lastLiveBBox = null;
      return;
    }
    var lw = cur ? (cur.t === 'marker' ? cur.lw * 5 : cur.lw) : 2;
    var pad = Math.max(lw * 2, 12);
    var view = { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight };
    var d = geom.intersectRect(geom.inflateRect(rect, pad), view);
    lastLiveBBox = next;
    if (!d || d.w <= 0 || d.h <= 0) return;
    liveCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
    liveCtx.clearRect(d.x, d.y, d.w, d.h);
    liveCtx.save();
    liveCtx.beginPath();
    liveCtx.rect(d.x, d.y, d.w, d.h);
    liveCtx.clip();
    if (sel) {
      liveCtx.save();
      liveCtx.beginPath();
      liveCtx.rect(sel.x, sel.y, sel.w, sel.h);
      liveCtx.clip();
      for (var i = 0; i < shapes.length; i++) {
        var b = shapeBBox(shapes[i]);
        if (geom.intersectRect(b, d)) {
          liveCtx.save();
          paintShape(liveCtx, shapes[i]);
          liveCtx.restore();
        }
      }
      if (cur) {
        liveCtx.save();
        paintShape(liveCtx, cur);
        liveCtx.restore();
      }
      liveCtx.restore();
    }
    if (detectRect) drawDetectHighlight(liveCtx, detectRect);
    liveCtx.restore();
    lastDirtyRatio = (d.w * d.h) / Math.max(1, window.innerWidth * window.innerHeight);
  }

  // 识别候选高亮：1px 虚线，与实线选区边框区分；只画在 #live 临时层
  function drawDetectHighlight(g, r) {
    if (!r || r.w <= 0 || r.h <= 0) return;
    g.save();
    g.strokeStyle = '#78a2ff';
    g.lineWidth = 1;
    g.setLineDash([4, 3]);
    g.strokeRect(r.x + 0.5, r.y + 0.5, Math.max(0, r.w - 1), Math.max(0, r.h - 1));
    g.restore();
  }

  // ---------- 窗口/控件自动识别（shot_detect） ----------

  function pointInRect(p, r) {
    return !!r && p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h;
  }

  function refreshHint() {
    if (longMode) return;
    if (detectRect) {
      var kindLabel = detectKind === 'element'
        ? T('shot.detect.kind.element')
        : T('shot.detect.kind.window');
      var line = TF('shot.detect.hint', {
        w: Math.round(detectRect.w),
        h: Math.round(detectRect.h),
        kind: kindLabel
      });
      if (detectNotice) line += ' · ' + detectNotice;
      hint.textContent = line;
      hint.hidden = false;
      hint.style.display = 'block';
      return;
    }
    if (detectNotice) {
      hint.textContent = detectNotice;
      hint.hidden = false;
      hint.style.display = 'block';
      return;
    }
    hint.textContent = T('shot.hint');
    if (sel) {
      hint.style.display = 'none';
    } else {
      hint.hidden = false;
      hint.style.display = 'block';
    }
  }

  function showDetectDegrade(reason) {
    detectNotice = reason === 'permission' ? T('shot.detect.permission') : T('shot.detect.degraded');
    if (detectNoticeTimer) clearTimeout(detectNoticeTimer);
    detectNoticeTimer = setTimeout(function () {
      detectNoticeTimer = null;
      detectNotice = '';
      refreshHint();
    }, 3000);
    refreshHint();
  }

  // 丢弃当前高亮并返回旧矩形；redraw=false 由调用方自己安排重绘
  function dropDetectRect(redraw) {
    if (!detectRect) return null;
    var old = detectRect;
    detectRect = null;
    detectKind = '';
    if (redraw !== false) requestDraw({ live: true });
    return old;
  }

  function queryDetect(p) {
    if (detectMode === 'off' || longMode || !scale) return;
    detectLatest = p;
    flushDetect();
  }

  function cancelDetect() {
    detectEpoch++;
    detectLatest = null;
    clearTimeout(detectTimer);
    detectTimer = null;
  }

  function flushDetect() {
    if (!detectLatest || detectInFlight || detectTimer !== null) return;
    var now = performance.now();
    var wait = detectLastAt + 80 - now;
    if (wait > 0) {
      detectTimer = setTimeout(function () {
        detectTimer = null;
        flushDetect();
      }, Math.ceil(wait));
      return;
    }
    var p = detectLatest, epoch = detectEpoch;
    detectLatest = null;
    if (dragging || moving || resizing || cur || tool || longMode || detectPending) return;
    detectLastAt = now;
    detectInFlight = true;
    var px = Math.round(p.x * scale + offX);
    var py = Math.round(p.y * scale + offY);
    invoke('shot_detect', { x: px, y: py, mode: detectMode })
      .then(function (res) {
        if (epoch !== detectEpoch) return;
        // 拖拽/工具/长图期间到达的过期结果直接丢弃
        if (dragging || moving || resizing || cur || tool || longMode) return;
        if (res && res.degrade) showDetectDegrade(res.degrade);
        if (!res || res.kind === 'none' || !res.w || !res.h) {
          if (dropDetectRect(true)) refreshHint();
          else if (detectNotice) refreshHint();
          return;
        }
        var nr = {
          x: (res.x - offX) / scale,
          y: (res.y - offY) / scale,
          w: res.w / scale,
          h: res.h / scale
        };
        var changed = !detectRect || detectRect.x !== nr.x || detectRect.y !== nr.y ||
          detectRect.w !== nr.w || detectRect.h !== nr.h || detectKind !== res.kind;
        detectRect = nr;
        detectKind = res.kind;
        if (changed) requestDraw({ live: true });
        refreshHint();
      })
      .catch(function () {
        if (epoch === detectEpoch && dropDetectRect(true)) refreshHint();
      })
      .finally(function () {
        detectInFlight = false;
        flushDetect();
      });
  }

  function recordPerf(ms) {
    if (!shotPerf) return;
    perfStats.frames++;
    perfStats.total += ms;
    if (ms > perfStats.max) perfStats.max = ms;
    perfStats.ratio += lastDirtyRatio;
    if (perfStats.frames >= 120) {
      console.log(
        '[shot-perf] avg=' + (perfStats.total / perfStats.frames).toFixed(2) +
        'ms max=' + perfStats.max.toFixed(2) +
        'ms redraw=' + ((perfStats.ratio / perfStats.frames) * 100).toFixed(1) + '%'
      );
      perfStats = { frames: 0, total: 0, max: 0, ratio: 0 };
    }
  }

  function flushFrame() {
    frameQueued = false;
    var nowFn = (typeof performance !== 'undefined' && performance.now) ? function () { return performance.now(); } : function () { return 0; };
    var t0 = nowFn();
    var did = false;
    if (dirtyMask) {
      dirtyMask = false;
      paintMask();
      lastDirtyRatio = 1;
      did = true;
    }
    if (dirtyAnnot) {
      dirtyAnnot = false;
      paintAnnotations();
      dirtyLiveAll = true;
      did = true;
    }
    if (dirtyLiveAll) {
      dirtyLiveAll = false;
      paintLiveAll();
      did = true;
    } else if (dirtyLive) {
      paintLiveDirty();
      did = true;
    }
    dirtyLive = false;
    if (did) recordPerf(nowFn() - t0);
  }

  function requestDraw(parts) {
    if (!parts) {
      dirtyMask = true;
      dirtyAnnot = true;
      dirtyLiveAll = true;
    } else {
      if (parts.mask) dirtyMask = true;
      if (parts.annot) dirtyAnnot = true;
      if (parts.liveAll) dirtyLiveAll = true;
      if (parts.live) dirtyLive = true;
    }
    if (frameQueued) return;
    frameQueued = true;
    if (typeof requestAnimationFrame === 'function') {
      requestAnimationFrame(flushFrame);
    } else {
      setTimeout(flushFrame, 0);
    }
  }

  // 同步全量重绘：状态发生结构性变化（撤销、提交、完成、选区变化）时用
  function draw() {
    dirtyMask = dirtyAnnot = dirtyLiveAll = dirtyLive = false;
    frameQueued = false;
    paintMask();
    paintAnnotations();
    paintLiveAll();
    lastDirtyRatio = 1;
  }

  // ---------- 标注绘制 ----------

  // 序号绘制辅助：直径随字号档位变化，注释最多渲染 40 字符，放不下时换边/截断
  function luminance(hex) {
    var c = String(hex || '').replace('#', '');
    if (c.length === 3) c = c[0] + c[0] + c[1] + c[1] + c[2] + c[2];
    if (c.length !== 6) return 0;
    var r = parseInt(c.slice(0, 2), 16) || 0;
    var g = parseInt(c.slice(2, 4), 16) || 0;
    var b = parseInt(c.slice(4, 6), 16) || 0;
    return (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  }

  function numberDiameter(size) {
    if (size === 14) return 18;
    if (size === 18) return 24;
    if (size === 26) return 34;
    return Math.round(size * 1.3);
  }

  function noteFont(size) {
    return size + 'px "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
  }

  function noteBase(s) {
    var note = s.note || '';
    return note.length > 40 ? note.slice(0, 40) + '…' : note;
  }

  function truncateToWidth(text, maxW) {
    if (maxW <= 0) return '';
    if (ctx.measureText(text).width <= maxW) return text;
    var ell = '…';
    if (ctx.measureText(ell).width > maxW) return '';
    for (var i = text.length - 1; i > 0; i--) {
      var cand = text.slice(0, i).replace(/…$/, '') + ell;
      if (ctx.measureText(cand).width <= maxW) return cand;
    }
    return ell;
  }

  function numberLayout(s) {
    var d = numberDiameter(s.size);
    var r = d / 2;
    var cx = s.x, cy = s.y;
    var lay = {
      cx: cx, cy: cy, r: r,
      digit: String(s.number),
      digitColor: luminance(s.color) > 0.6 ? '#1c1c1c' : '#ffffff',
      noteText: '', noteX: 0, noteY: cy, noteW: 0
    };
    var note = noteBase(s);
    if (!note) return lay;
    ctx.font = noteFont(s.size);
    var gap = 6;
    var boundL = sel ? sel.x : 0;
    var boundR = sel ? sel.x + sel.w : window.innerWidth;
    var fullW = ctx.measureText(note).width;
    var rightX = cx + r + gap;
    if (rightX + fullW <= boundR) {
      lay.noteText = note; lay.noteX = rightX; lay.noteW = fullW;
      return lay;
    }
    var leftEdge = cx - r - gap;
    if (leftEdge - fullW >= boundL) {
      lay.noteText = note; lay.noteX = leftEdge - fullW; lay.noteW = fullW;
      return lay;
    }
    var availR = boundR - rightX;
    var availL = leftEdge - boundL;
    var useRight = availR >= availL;
    var fitted = truncateToWidth(note, useRight ? availR : availL);
    if (!fitted) return lay;
    var fw = ctx.measureText(fitted).width;
    lay.noteText = fitted;
    lay.noteW = fw;
    lay.noteX = useRight ? rightX : leftEdge - fw;
    return lay;
  }

  // 把 shapes + cur 画到给定 ctx（CSS 像素坐标系，裁剪到选区）
  function drawAnnotations(g) {
    if (!sel) return;
    g.save();
    g.beginPath();
    g.rect(sel.x, sel.y, sel.w, sel.h);
    g.clip();
    for (var i = 0; i < shapes.length; i++) paintShape(g, shapes[i]);
    if (cur) paintShape(g, cur);
    g.restore();
  }

  function paintShape(g, s) {
    g.lineWidth = s.lw;
    g.strokeStyle = s.color;
    g.lineJoin = 'round';
    g.lineCap = 'round';
    if (s.t === 'rect') {
      g.strokeRect(s.x + s.lw / 2, s.y + s.lw / 2, Math.max(1, s.w - s.lw), Math.max(1, s.h - s.lw));
    } else if (s.t === 'ellipse') {
      g.beginPath();
      g.ellipse(
        s.x + s.w / 2, s.y + s.h / 2,
        Math.max(1, s.w / 2 - s.lw / 2), Math.max(1, s.h / 2 - s.lw / 2),
        0, 0, Math.PI * 2
      );
      g.stroke();
    } else if (s.t === 'arrow') {
      var dx = s.x2 - s.x1;
      var dy = s.y2 - s.y1;
      var len = Math.hypot(dx, dy) || 1;
      var head = Math.max(9, s.lw * 3.2);
      var bx = s.x2 - dx / len * head;
      var by = s.y2 - dy / len * head;
      var nx = -dy / len * head * .5;
      var ny = dx / len * head * .5;
      g.beginPath();
      g.moveTo(s.x1, s.y1);
      g.lineTo(s.x2, s.y2);
      g.moveTo(s.x2, s.y2); g.lineTo(bx + nx, by + ny);
      g.moveTo(s.x2, s.y2); g.lineTo(bx - nx, by - ny);
      g.stroke();
    } else if (s.t === 'pen' || s.t === 'marker') {
      if (s.t === 'marker') {
        g.globalAlpha = .38;
        g.lineWidth = s.lw * 5;
        g.lineCap = 'square';
      }
      g.beginPath();
      g.moveTo(s.pts[0].x, s.pts[0].y);
      for (var i = 1; i < s.pts.length; i++) g.lineTo(s.pts[i].x, s.pts[i].y);
      if (s.pts.length === 1) g.lineTo(s.pts[0].x + .01, s.pts[0].y);
      g.stroke();
      g.globalAlpha = 1;
    } else if (s.t === 'mosaic') {
      // 把选区里的原图缩小到 1/10 再放大回来，就是马赛克；tile 走缓存
      var tile = mosaicTile(s);
      g.imageSmoothingEnabled = false;
      g.drawImage(tile, 0, 0, tile.width, tile.height, s.x, s.y, s.w, s.h);
      g.imageSmoothingEnabled = true;
    } else if (s.t === 'text') {
      g.fillStyle = s.color;
      g.font = s.size + 'px "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
      g.textBaseline = 'top';
      var lines = s.text.split('\n');
      for (var li = 0; li < lines.length; li++) {
        g.fillText(lines[li], s.x, s.y + li * s.size * 1.3);
      }
    } else if (s.t === 'line') {
      g.beginPath();
      g.moveTo(s.x1, s.y1);
      g.lineTo(s.x2, s.y2);
      g.stroke();
    } else if (s.t === 'number') {
      var lay = numberLayout(s);
      g.save();
      g.fillStyle = s.color;
      g.strokeStyle = s.color;
      g.lineWidth = Math.max(1, s.size * 0.08);
      g.beginPath();
      g.arc(lay.cx, lay.cy, lay.r, 0, Math.PI * 2);
      g.fill();
      g.stroke();
      g.fillStyle = lay.digitColor;
      g.font = '600 ' + s.size + 'px "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.fillText(lay.digit, lay.cx, lay.cy + 0.5);
      if (lay.noteText) {
        g.fillStyle = s.color;
        g.font = noteFont(s.size);
        g.textAlign = 'left';
        g.fillText(lay.noteText, lay.noteX, lay.noteY + 0.5);
      }
      g.restore();
    }
  }

  // ---------- 撤销 / 重做 ----------

  function pushUndo() {
    undoStack.push(shapes.slice());
    if (undoStack.length > 60) undoStack.shift();
    redoStack.length = 0;
  }

  function undo() {
    if (!undoStack.length) return;
    redoStack.push(shapes.slice());
    shapes = undoStack.pop();
    draw();
    placeBar();
  }

  function redo() {
    if (!redoStack.length) return;
    undoStack.push(shapes.slice());
    shapes = redoStack.pop();
    draw();
    placeBar();
  }

  // ---------- 工具 ----------

  function setTool(t) {
    tool = t;
    if (t) {
      // 工具激活时不显示/不查询识别高亮
      detectPending = null;
      if (dropDetectRect(true)) refreshHint();
    }
    var btns = document.querySelectorAll('#bar .tool');
    for (var i = 0; i < btns.length; i++) {
      btns[i].classList.toggle('active', btns[i].getAttribute('data-tool') === t);
    }
  }

  function shapeBBox(s) {
    if (s.t === 'pen' || s.t === 'marker') {
      var minx = Infinity, miny = Infinity, maxx = -Infinity, maxy = -Infinity;
      for (var i = 0; i < s.pts.length; i++) {
        minx = Math.min(minx, s.pts[i].x);
        miny = Math.min(miny, s.pts[i].y);
        maxx = Math.max(maxx, s.pts[i].x);
        maxy = Math.max(maxy, s.pts[i].y);
      }
      return { x: minx, y: miny, w: maxx - minx, h: maxy - miny };
    }
    if (s.t === 'arrow' || s.t === 'line') {
      return {
        x: Math.min(s.x1, s.x2), y: Math.min(s.y1, s.y2),
        w: Math.abs(s.x2 - s.x1), h: Math.abs(s.y2 - s.y1)
      };
    }
    if (s.t === 'number') {
      var lay = numberLayout(s);
      var x0 = lay.cx - lay.r, y0 = lay.cy - lay.r;
      var x1 = lay.cx + lay.r, y1 = lay.cy + lay.r;
      if (lay.noteText) {
        x0 = Math.min(x0, lay.noteX);
        x1 = Math.max(x1, lay.noteX + lay.noteW);
        y0 = Math.min(y0, lay.cy - s.size * 0.7);
        y1 = Math.max(y1, lay.cy + s.size * 0.7);
      }
      return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    }
    if (s.t === 'text') {
      ctx.font = s.size + 'px "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
      var lines = s.text.split('\n');
      var w = 0;
      for (var li = 0; li < lines.length; li++) {
        w = Math.max(w, ctx.measureText(lines[li]).width);
      }
      return { x: s.x, y: s.y, w: w, h: lines.length * s.size * 1.3 };
    }
    return { x: s.x, y: s.y, w: s.w, h: s.h };
  }

  function eraseAt(p) {
    var pad = 8;
    var removed = false;
    shapes = shapes.filter(function (s) {
      var b = shapeBBox(s);
      var hit = p.x >= b.x - pad && p.x <= b.x + b.w + pad &&
        p.y >= b.y - pad && p.y <= b.y + b.h + pad;
      if (hit) removed = true;
      return !hit;
    });
    if (removed) requestDraw({ annot: true });
  }

  function startShape(t, p) {
    if (t === 'text') {
      setTool(null);
      openTextEditor(p.x, p.y);
      return;
    }
    if (t === 'number') {
      setTool(null);
      openNumberEditor(p.x, p.y, null);
      return;
    }
    if (t === 'eraser') {
      erasing = true;
      eraserSnap = shapes.slice();
      eraseAt(p);
      return;
    }
    anchor = p;
    if (t === 'pen' || t === 'marker') {
      cur = { t: t, pts: [{ x: p.x, y: p.y }], color: color, lw: WIDTHS[widthIdx] };
    } else if (t === 'arrow' || t === 'line') {
      cur = { t: t, x1: p.x, y1: p.y, x2: p.x, y2: p.y, color: color, lw: WIDTHS[widthIdx] };
    } else {
      cur = { t: t, x: p.x, y: p.y, w: 0, h: 0, color: color, lw: WIDTHS[widthIdx] };
    }
    draw();
  }

  function moveShape(p, shiftKey) {
    if (erasing) {
      eraseAt(p);
      return;
    }
    if (!cur) return;
    if (cur.t === 'pen' || cur.t === 'marker') {
      cur.pts.push({ x: p.x, y: p.y });
    } else if (cur.t === 'arrow') {
      cur.x2 = p.x;
      cur.y2 = p.y;
    } else if (cur.t === 'line') {
      if (shiftKey) {
        var snapped = geom.snapAngle(cur.x1, cur.y1, p.x, p.y);
        cur.x2 = snapped.x;
        cur.y2 = snapped.y;
      } else {
        cur.x2 = p.x;
        cur.y2 = p.y;
      }
    } else {
      cur.x = Math.min(anchor.x, p.x);
      cur.y = Math.min(anchor.y, p.y);
      cur.w = Math.abs(p.x - anchor.x);
      cur.h = Math.abs(p.y - anchor.y);
    }
    requestDraw({ live: true });
  }

  function pathLength(s) {
    var d = 0;
    for (var i = 1; i < s.pts.length; i++) {
      d += Math.hypot(s.pts[i].x - s.pts[i - 1].x, s.pts[i].y - s.pts[i - 1].y);
    }
    return d;
  }

  function finishShape() {
    var s = cur;
    cur = null;
    if (!s) return;
    var ok = false;
    if (s.t === 'rect' || s.t === 'ellipse' || s.t === 'mosaic') {
      ok = s.w >= 3 && s.h >= 3;
    } else if (s.t === 'arrow' || s.t === 'line') {
      ok = Math.hypot(s.x2 - s.x1, s.y2 - s.y1) >= 4;
    } else {
      ok = pathLength(s) >= 3;
    }
    if (ok) {
      pushUndo();
      shapes.push(s);
      placeBar();
      // 一次成型的工具画完即退出；画笔/荧光笔/橡皮保持连续
      if (s.t === 'rect' || s.t === 'ellipse' || s.t === 'arrow' || s.t === 'mosaic' || s.t === 'line') {
        setTool(null);
      }
    }
    draw();
  }

  function endErase() {
    erasing = false;
    if (eraserSnap && eraserSnap.length !== shapes.length) {
      undoStack.push(eraserSnap);
      if (undoStack.length > 60) undoStack.shift();
      redoStack.length = 0;
      placeBar();
    }
    eraserSnap = null;
  }

  // ---------- 文字 ----------

  function openTextEditor(x, y) {
    var fs = TEXT_SIZES[widthIdx];
    x = Math.max(4, Math.min(x, window.innerWidth - 80));
    y = Math.max(4, Math.min(y, window.innerHeight - fs * 2));
    textEditing = { kind: 'text', x: x, y: y, size: fs };
    textInput.value = '';
    textInput.placeholder = '';
    textInput.removeAttribute('title');
    textInput.style.left = x + 'px';
    textInput.style.top = y + 'px';
    textInput.style.color = color;
    textInput.style.caretColor = color;
    textInput.style.font = fs + 'px/1.3 "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
    textInput.style.width = '60px';
    textInput.style.height = (fs * 1.3 + 8) + 'px';
    textInput.style.display = 'block';
    textInput.focus();
    autoSizeText();
  }

  // 序号输入：新序号以点击位置为圆心；editIndex 不为空时改号并预填当前内容
  function openNumberEditor(x, y, editIndex) {
    var existing = editIndex != null ? shapes[editIndex] : null;
    var fs = existing ? existing.size : TEXT_SIZES[widthIdx];
    var cx = existing ? existing.x : x;
    var cy = existing ? existing.y : y;
    var bx = existing ? cx : x - 4;
    var by = existing ? cy - fs * 0.7 : y - fs * 0.7;
    bx = Math.max(4, Math.min(bx, window.innerWidth - 80));
    by = Math.max(4, Math.min(by, window.innerHeight - fs * 2));
    var col = existing ? existing.color : color;
    textEditing = {
      kind: 'number', x: bx, y: by, size: fs,
      cx: cx, cy: cy, editIndex: editIndex
    };
    textInput.value = existing
      ? (String(existing.number) + (existing.note ? ' ' + existing.note : ''))
      : '';
    textInput.placeholder = T('shot.number.placeholder');
    textInput.title = T('shot.number.hint');
    textInput.style.left = bx + 'px';
    textInput.style.top = by + 'px';
    textInput.style.color = col;
    textInput.style.caretColor = col;
    textInput.style.font = fs + 'px/1.3 "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
    textInput.style.width = '60px';
    textInput.style.height = (fs * 1.3 + 8) + 'px';
    textInput.style.display = 'block';
    textInput.focus();
    autoSizeText();
  }

  function autoSizeText() {
    if (!textEditing) return;
    var fs = textEditing.size;
    ctx.font = fs + 'px "Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
    var lines = textInput.value.split('\n');
    var w = 20;
    for (var i = 0; i < lines.length; i++) {
      w = Math.max(w, ctx.measureText(lines[i] || ' ').width);
    }
    var maxW = window.innerWidth - textEditing.x - 8;
    textInput.style.width = Math.max(60, Math.min(w + 12, maxW)) + 'px';
    textInput.style.height = (lines.length * fs * 1.3 + 8) + 'px';
  }

  function commitText() {
    if (!textEditing) return;
    var editing = textEditing;
    if (editing.kind === 'number') {
      var res = geom.nextNumber(textInput.value, numberCounter);
      if (res) {
        pushUndo();
        if (editing.editIndex != null && shapes[editing.editIndex]) {
          var old = shapes[editing.editIndex];
          shapes[editing.editIndex] = {
            t: 'number', x: old.x, y: old.y,
            number: res.number, note: res.note,
            color: old.color, size: old.size
          };
        } else {
          shapes.push({
            t: 'number', x: editing.cx, y: editing.cy,
            number: res.number, note: res.note,
            color: color, size: editing.size
          });
        }
        numberCounter = Math.max(numberCounter, res.next);
        placeBar();
      }
    } else {
      var v = textInput.value.replace(/\s+$/, '');
      if (v) {
        pushUndo();
        shapes.push({ t: 'text', x: editing.x, y: editing.y, text: v, color: color, size: editing.size });
        placeBar();
      }
    }
    textEditing = null;
    textInput.style.display = 'none';
    textInput.value = '';
    textInput.placeholder = '';
    textInput.removeAttribute('title');
    draw();
  }

  function cancelText() {
    textEditing = null;
    textInput.style.display = 'none';
    textInput.value = '';
    textInput.placeholder = '';
    textInput.removeAttribute('title');
  }

  textInput.addEventListener('keydown', function (e) {
    e.stopPropagation();
    if (e.key === 'Escape') {
      e.preventDefault();
      cancelText();
    } else if (e.key === 'Enter' && (!e.shiftKey || (textEditing && textEditing.kind === 'number'))) {
      e.preventDefault();
      commitText();
    }
  });
  textInput.addEventListener('input', function () {
    if (textEditing && textEditing.kind === 'number') {
      textInput.value = textInput.value.replace(/[\r\n]+/g, ' ');
    }
    autoSizeText();
  });
  textInput.addEventListener('blur', function () {
    if (textEditing) commitText();
  });

  // ---------- 合成与提交 ----------

  // 把"选区原始画面 + 标注"合成一张物理像素的 PNG data URL
  function compositeOverlay() {
    var W = Math.max(1, Math.round(sel.w * scale));
    var H = Math.max(1, Math.round(sel.h * scale));
    var c = document.createElement('canvas');
    c.width = W;
    c.height = H;
    var g = c.getContext('2d');
    g.drawImage(bg, sel.x * scale + offX, sel.y * scale + offY, sel.w * scale, sel.h * scale, 0, 0, W, H);
    g.scale(scale, scale);
    g.translate(-sel.x, -sel.y);
    drawAnnotations(g);
    return c.toDataURL('image/png');
  }

  function submit(action) {
    if (!sel || sel.w < 3 || sel.h < 3) {
      showError(T('shot.err.noSelection'));
      return;
    }
    if (textEditing) commitText();
    // 提交前刷新偏移：窗口可能在落位/约束重算后挪过，坐标必须按最终位置换算
    invoke('screenshot_offset')
      .then(applyOffset)
      .catch(function () {})
      .then(function () {
        submitNow(action);
      });
  }

  function submitNow(action) {
    var x = Math.round(sel.x * scale + offX);
    var y = Math.round(sel.y * scale + offY);
    var w = Math.max(1, Math.round(sel.w * scale));
    var h = Math.max(1, Math.round(sel.h * scale));
    var payload = { action: action, x: x, y: y, w: w, h: h };
    if (shapes.length > 0) payload.overlay = compositeOverlay();
    bar.style.display = 'none';
    palette.style.display = 'none';
    invoke('screenshot_finish', payload)
      .catch(function (e) {
        showError(String(e));
        bar.style.display = 'flex';
      });
  }

  function cancel() {
    invoke('screenshot_cancel').catch(function () {});
  }

  // 长截图：覆盖层留下（鼠标已由后端设为穿透），用户直接滚动底下的窗口。
  function startLong() {
    if (shapes.length > 0) {
      showError(T('shot.err.noAnnotations'));
      return;
    }
    if (!sel || sel.w < 3 || sel.h < 3) {
      showError(T('shot.err.noSelection'));
      return;
    }
    invoke('screenshot_offset')
      .then(applyOffset)
      .catch(function () {})
      .then(function () {
        startLongNow();
      });
  }

  function startLongNow() {
    var x = Math.round(sel.x * scale + offX);
    var y = Math.round(sel.y * scale + offY);
    var w = Math.max(1, Math.round(sel.w * scale));
    var h = Math.max(1, Math.round(sel.h * scale));
    invoke('screenshot_long_start', { x: x, y: y, w: w, h: h })
      .then(function () {
        longMode = true;
        longRows = 0;
        detectPending = null;
        dropDetectRect(true);
        // 长图不支持叠加标注：直线与序号按钮置灰
        var lineBtn = document.querySelector('#bar .tool[data-tool="line"]');
        var numBtn = document.querySelector('#bar .tool[data-tool="number"]');
        if (lineBtn) lineBtn.disabled = true;
        if (numBtn) numBtn.disabled = true;
        bg.style.display = 'none'; // 露出底下的真实页面
        bar.style.display = 'none';
        palette.style.display = 'none';
        hint.textContent = T('shot.long.hint');
        hint.hidden = false;
        hint.style.display = 'block';
        errorEl.style.display = 'none';
        requestDraw({ mask: true });
        pollLong();
      })
      .catch(function (e) {
        showError(String(e));
      });
  }

  // 轮询拼接进度：rows 是已追加的物理像素行数
  function pollLong() {
    if (!longMode) return;
    invoke('screenshot_long_status')
      .then(function (s) {
        if (!longMode) return;
        if (!s.running) {
          longMode = false;
          hint.textContent = T('shot.long.saving');
          return;
        }
        longRows = s.rows || 0;
        if (s.message) {
          hint.textContent = T(s.message, 'shot.long.state.scrolling');
        }
        requestDraw({ mask: true });
        longTimer = setTimeout(pollLong, 300);
      })
      .catch(function () {
        longTimer = setTimeout(pollLong, 600);
      });
  }

  // ---------- 工具栏 ----------

  function placeBar() {
    palette.style.display = 'none';
    if (!sel || sel.w < 3 || sel.h < 3) {
      bar.style.display = 'none';
      return;
    }
    bar.style.display = 'flex';
    btnUndo.disabled = undoStack.length === 0;
    btnRedo.disabled = redoStack.length === 0;
    btnLong.disabled = shapes.length > 0;
    var areas = workAreas.map(function (a) {
      return { x: (a[0] - offX) / scale, y: (a[1] - offY) / scale,
        w: a[2] / scale, h: a[3] / scale };
    });
    var area = geom.barArea(sel, areas,
      { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight });
    bar.style.maxWidth = Math.max(1, area.w - 8) + 'px';
    bar.style.maxHeight = Math.max(1, area.h - 8) + 'px';
    var pos = geom.barPosition(sel, area, bar.offsetWidth, bar.offsetHeight);
    bar.style.left = pos.x + 'px';
    bar.style.top = pos.y + 'px';
  }

  function refreshWidthDot() {
    var sizes = [5, 8, 12];
    widthDot.style.width = sizes[widthIdx] + 'px';
    widthDot.style.height = sizes[widthIdx] + 'px';
  }

  function buildPalette() {
    COLORS.forEach(function (c) {
      var b = document.createElement('button');
      b.className = 'swatch';
      b.style.background = c;
      b.title = c;
      b.addEventListener('click', function () {
        color = c;
        colorDot.style.background = c;
        palette.style.display = 'none';
      });
      palette.appendChild(b);
    });
    colorDot.style.background = color;
  }

  var toolBtns = document.querySelectorAll('#bar .tool');
  for (var ti = 0; ti < toolBtns.length; ti++) {
    (function (b) {
      b.addEventListener('click', function () {
        if (textEditing) commitText();
        var t = b.getAttribute('data-tool');
        setTool(tool === t ? null : t);
      });
    })(toolBtns[ti]);
  }

  btnColor.addEventListener('click', function () {
    if (textEditing) commitText();
    if (palette.style.display === 'flex') {
      palette.style.display = 'none';
      return;
    }
    var r = btnColor.getBoundingClientRect();
    var pw = palette.offsetWidth || 220;
    var px = Math.max(4, Math.min(r.left - 40, window.innerWidth - pw - 4));
    var py = r.top > 120 ? r.top - 60 : r.bottom + 8;
    palette.style.left = px + 'px';
    palette.style.top = py + 'px';
    palette.style.display = 'flex';
  });

  btnWidth.addEventListener('click', function () {
    widthIdx = (widthIdx + 1) % WIDTHS.length;
    refreshWidthDot();
  });

  btnUndo.addEventListener('click', undo);
  btnRedo.addEventListener('click', redo);

  // ---------- 鼠标 ----------

  function insideSel(p) {
    return !!(sel && sel.w >= 3 && sel.h >= 3 &&
      p.x >= sel.x && p.x <= sel.x + sel.w &&
      p.y >= sel.y && p.y <= sel.y + sel.h);
  }

  // 八向缩放手柄命中：四个角与四条边的中点各有一个半径 RESIZE_GRIP 的命中区，角优先。
  function handleAt(p) {
    if (!sel) return null;
    return geom.hitHandle(sel, p.x, p.y, RESIZE_GRIP);
  }

  function handleCursor(handle) {
    if (handle === 'nw' || handle === 'se') return 'nwse-resize';
    if (handle === 'ne' || handle === 'sw') return 'nesw-resize';
    if (handle === 'e' || handle === 'w') return 'ew-resize';
    return 'ns-resize';
  }

  function shiftShape(s, dx, dy) {
    var c = {};
    for (var k in s) c[k] = s[k];
    if (s.t === 'pen' || s.t === 'marker') {
      c.pts = s.pts.map(function (pt) { return { x: pt.x + dx, y: pt.y + dy }; });
    } else if (s.t === 'arrow' || s.t === 'line') {
      c.x1 = s.x1 + dx;
      c.y1 = s.y1 + dy;
      c.x2 = s.x2 + dx;
      c.y2 = s.y2 + dy;
    } else {
      c.x = s.x + dx;
      c.y = s.y + dy;
    }
    return c;
  }

  canvas.addEventListener('pointerleave', function () {
    cancelDetect();
    if (dropDetectRect(true)) refreshHint();
  });
  canvas.addEventListener('pointerdown', function (e) {
    cancelDetect();
    if (e.button !== 0) return;
    if (textEditing) {
      commitText();
      return;
    }
    canvas.setPointerCapture(e.pointerId);
    var p = { x: e.clientX, y: e.clientY };
    var inSel = insideSel(p);
    if (tool && inSel) {
      // 文字/序号工具：pointerdown 的默认动作会把焦点移到 body，刚 focus() 的
      // textarea 紧接着就 blur，blur 里又 commitText 掉空内容——表现为
      // "点了没反应、打不了字"。取消默认动作，焦点才能留在 textarea 里。
      if (tool === 'text' || tool === 'number') e.preventDefault();
      startShape(tool, p);
      return;
    }
    // 按下前记录是否命中当前识别高亮的目标（单击选中候选）
    var hoverDetect = (!tool && !longMode && pointInRect(p, detectRect))
      ? { x: detectRect.x, y: detectRect.y, w: detectRect.w, h: detectRect.h }
      : null;
    var hadDetect = !!dropDetectRect(true);
    if (!tool && !longMode) {
      // 手柄命中区与选区重叠，必须先判手柄再判"选区内移动"
      var handle = handleAt(p);
      if (handle) {
        if (hadDetect) refreshHint();
        resizing = true;
        resizeStarted = false;
        resizeEdge = handle;
        resizeSel = { x: sel.x, y: sel.y, w: sel.w, h: sel.h };
        resizeStart = p;
        resizeShapes = shapes;
        return;
      }
    }
    if (hoverDetect) {
      // 命中高亮目标：先待定，位移 <3px 松手即选中该目标；≥3px 转为正常框选/移动
      detectPending = { p0: p, rect: hoverDetect };
      return;
    }
    if (hadDetect) refreshHint();
    if (inSel && !longMode) {
      // 已有选区：拖选区内是整体移动位置（长图模式选区固定，不参与移动）
      moving = true;
      moveStarted = false;
      moveAnchor = p;
      moveSel = { x: sel.x, y: sel.y, w: sel.w, h: sel.h };
      moveShapes = shapes;
      return;
    }
    dragging = true;
    anchor = p;
    selBeforeDrag = sel;
    sel = { x: p.x, y: p.y, w: 0, h: 0 };
    bar.style.display = 'none';
    hint.style.display = 'none';
    palette.style.display = 'none';
    errorEl.style.display = 'none';
    requestDraw({ mask: true });
  });

  // 识别候选待定状态被拖动打破：放弃识别，按按下点进入正常框选/选区内移动
  function beginDetectFallback(dp) {
    detectPending = null;
    var p0 = dp.p0;
    if (insideSel(p0) && !longMode) {
      moving = true;
      moveStarted = false;
      moveAnchor = p0;
      moveSel = { x: sel.x, y: sel.y, w: sel.w, h: sel.h };
      moveShapes = shapes;
      return;
    }
    dragging = true;
    anchor = p0;
    selBeforeDrag = sel;
    sel = { x: p0.x, y: p0.y, w: 0, h: 0 };
    bar.style.display = 'none';
    hint.style.display = 'none';
    palette.style.display = 'none';
    errorEl.style.display = 'none';
    requestDraw({ mask: true });
  }

  canvas.addEventListener('pointermove', function (e) {
    var p = { x: e.clientX, y: e.clientY };
    if (cur || erasing) {
      moveShape(p, e.shiftKey);
      return;
    }
    if (detectPending) {
      var dp = detectPending.p0;
      if (Math.hypot(p.x - dp.x, p.y - dp.y) < 3) return;
      beginDetectFallback(detectPending);
      // 不 return：继续走下面的移动/框选分支
    }
    if (resizing) {
      sel = geom.resizeBox(resizeSel, resizeEdge, p.x - resizeStart.x, p.y - resizeStart.y,
        { w: window.innerWidth, h: window.innerHeight });
      var odx = sel.x - resizeSel.x;
      var ody = sel.y - resizeSel.y;
      if (odx || ody) {
        shapes = resizeShapes.map(function (s) { return shiftShape(s, odx, ody); });
      } else {
        shapes = resizeShapes;
      }
      if (!resizeStarted && (sel.x !== resizeSel.x || sel.y !== resizeSel.y ||
          sel.w !== resizeSel.w || sel.h !== resizeSel.h)) {
        // 与移动一致：真的改了尺寸才收浮层，单纯点一下手柄不该闪
        resizeStarted = true;
        bar.style.display = 'none';
        hint.style.display = 'none';
        palette.style.display = 'none';
        errorEl.style.display = 'none';
      }
      bgVersion++;
      requestDraw({ mask: true, annot: true });
      return;
    }
    if (moving) {
      var nx = Math.min(Math.max(0, moveSel.x + p.x - moveAnchor.x), Math.max(0, window.innerWidth - moveSel.w));
      var ny = Math.min(Math.max(0, moveSel.y + p.y - moveAnchor.y), Math.max(0, window.innerHeight - moveSel.h));
      var dx = nx - moveSel.x;
      var dy = ny - moveSel.y;
      sel = { x: nx, y: ny, w: moveSel.w, h: moveSel.h };
      if (dx || dy) {
        if (!moveStarted) {
          // 第一次真正移动时才收起浮层，避免单击/双击时闪烁。
          // 移动位置本身不进标注撤销栈（撤销只回退标注），否则会在原地留下错位的标注。
          moveStarted = true;
          bar.style.display = 'none';
          hint.style.display = 'none';
          palette.style.display = 'none';
          errorEl.style.display = 'none';
        }
        shapes = moveShapes.map(function (s) { return shiftShape(s, dx, dy); });
        bgVersion++;
      }
      requestDraw({ mask: true, annot: true });
      return;
    }
    if (!dragging || !anchor) {
      var hoverHandle = (!tool && !longMode) ? handleAt(p) : null;
      canvas.style.cursor = hoverHandle ? handleCursor(hoverHandle)
        : ((!tool && insideSel(p)) ? 'move' : 'crosshair');
      if (!tool && !longMode) queryDetect(p);
      return;
    }
    sel = {
      x: Math.min(anchor.x, p.x),
      y: Math.min(anchor.y, p.y),
      w: Math.abs(p.x - anchor.x),
      h: Math.abs(p.y - anchor.y)
    };
    requestDraw({ mask: true });
  });

  canvas.addEventListener('pointerup', function (e) {
    if (e.button !== 0) return;
    if (cur) {
      finishShape();
      return;
    }
    if (erasing) {
      endErase();
      return;
    }
    if (detectPending) {
      // 纯点击（位移 <3px）命中高亮目标：直接选中该目标，排在"恢复上一个选区"之前
      var dp = detectPending;
      detectPending = null;
      if (textEditing) commitText();
      sel = { x: dp.rect.x, y: dp.rect.y, w: dp.rect.w, h: dp.rect.h };
      draw();
      placeBar();
      refreshHint();
      return;
    }
    if (resizing) {
      resizing = false;
      resizeEdge = null;
      resizeSel = null;
      resizeStart = null;
      resizeShapes = null;
      draw();
      placeBar();
      return;
    }
    if (moving) {
      moving = false;
      moveAnchor = null;
      moveSel = null;
      moveShapes = null;
      draw();
      placeBar();
      return;
    }
    if (!dragging) return;
    dragging = false;
    // 纯点击没拖出新选区：恢复原选区（否则双击复制会丢选区）
    if (sel && sel.w < 3 && sel.h < 3 && selBeforeDrag) {
      sel = selBeforeDrag;
    }
    placeBar();
  });

  function hitNumberIndex(p) {
    if (!sel || longMode) return -1;
    for (var i = shapes.length - 1; i >= 0; i--) {
      var s = shapes[i];
      if (s.t !== 'number') continue;
      var lay = numberLayout(s);
      if (Math.hypot(p.x - lay.cx, p.y - lay.cy) <= lay.r + 3) return i;
      if (lay.noteText &&
          p.x >= lay.noteX - 2 && p.x <= lay.noteX + lay.noteW + 2 &&
          p.y >= lay.cy - s.size * 0.7 && p.y <= lay.cy + s.size * 0.7) {
        return i;
      }
    }
    return -1;
  }

  canvas.addEventListener('dblclick', function (e) {
    if (!tool && !longMode && sel) {
      var idx = hitNumberIndex({ x: e.clientX, y: e.clientY });
      if (idx >= 0) {
        if (textEditing) commitText();
        openNumberEditor(0, 0, idx);
        return;
      }
    }
    submit('copy');
  });

  document.addEventListener('contextmenu', function (e) {
    e.preventDefault();
    cancel();
  });

  var TOOL_KEYS = { 1: 'rect', 2: 'ellipse', 3: 'arrow', 4: 'pen', 5: 'marker', 6: 'mosaic', 7: 'text', 8: 'eraser', 9: 'line', 0: 'number' };
  var TOOL_NUMS = { rect: 1, ellipse: 2, arrow: 3, pen: 4, marker: 5, mosaic: 6, text: 7, eraser: 8, line: 9, number: 0 };

  document.addEventListener('keydown', function (e) {
    if (textInput.style.display === 'block') return;
    if (!e.ctrlKey && !e.metaKey && !e.altKey && !tool && !longMode && sel) {
      var step = e.shiftKey ? 10 : 1;
      var nudgeX = 0, nudgeY = 0;
      var nk = e.key;
      if (nk === 'ArrowLeft' || nk === 'a' || nk === 'A') nudgeX = -step;
      else if (nk === 'ArrowRight' || nk === 'd' || nk === 'D') nudgeX = step;
      else if (nk === 'ArrowUp' || nk === 'w' || nk === 'W') nudgeY = -step;
      else if (nk === 'ArrowDown' || nk === 's' || nk === 'S') nudgeY = step;
      if (nudgeX || nudgeY) {
        e.preventDefault();
        var moved = geom.nudge(sel, nudgeX, nudgeY, { w: window.innerWidth, h: window.innerHeight });
        var mdx = moved.x - sel.x;
        var mdy = moved.y - sel.y;
        if (mdx || mdy) {
          sel = moved;
          if (shapes.length) {
            shapes = shapes.map(function (s) { return shiftShape(s, mdx, mdy); });
          }
          bgVersion++;
          draw();
          if (bar.style.display === 'flex') placeBar();
        }
        return;
      }
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      cancel();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      submit('copy');
    } else if (e.ctrlKey && !e.shiftKey && (e.key === 'z' || e.key === 'Z')) {
      e.preventDefault();
      undo();
    } else if ((e.ctrlKey && (e.key === 'y' || e.key === 'Y')) ||
      (e.ctrlKey && e.shiftKey && (e.key === 'z' || e.key === 'Z'))) {
      e.preventDefault();
      redo();
    } else if (e.ctrlKey && (e.key === 's' || e.key === 'S')) {
      e.preventDefault();
      submit('save');
    } else if (!e.ctrlKey && TOOL_KEYS[e.key]) {
      if (bar.style.display === 'flex' && !longMode) {
        e.preventDefault();
        var t = TOOL_KEYS[e.key];
        setTool(tool === t ? null : t);
      }
    }
  });

  document.getElementById('btn-copy').addEventListener('click', function () { submit('copy'); });
  document.getElementById('btn-ocr').addEventListener('click', function () { submit('ocr'); });
  document.getElementById('btn-long').addEventListener('click', startLong);
  document.getElementById('btn-save').addEventListener('click', function () { submit('save'); });
  document.getElementById('btn-pin').addEventListener('click', function () { submit('pin'); });
  document.getElementById('btn-cancel').addEventListener('click', cancel);
  window.addEventListener('resize', resize);

  // ---------- 取图 ----------

  buildPalette();
  refreshWidthDot();

  // 识别模式来自设置（off / window / smart）；读取失败保持默认 window
  invoke('get_settings')
    .then(function (s) {
      if (s && s.shot_detect_mode) detectMode = String(s.shot_detect_mode);
    })
    .catch(function () {});

  function applyOffset(o) {
    if (!o) return;
    var nx = o.off_x | 0, ny = o.off_y | 0;
    var nw = o.view_w || 0, nh = o.view_h || 0;
    if (nx === offX && ny === offY && nw === viewW && nh === viewH) return;
    offX = nx; offY = ny;
    if (nw) viewW = nw;
    if (nh) viewH = nh;
    resize();
  }

  // 窗口落位是异步的（菜单栏约束重算还会再挪），落位后刷新映射
  function pollOffset() {
    invoke('screenshot_offset')
      .then(applyOffset)
      .catch(function () {});
  }

  invoke('screenshot_begin')
    .then(function (info) {
      shotW = info.width;
      workAreas = info.work_areas || [];
      shotH = info.height;
      offX = info.off_x || 0;
      offY = info.off_y || 0;
      viewW = info.view_w || shotW;
      viewH = info.view_h || shotH;
      bg.src = info.data_url;
      resize();
      [300, 800, 1500].forEach(function (ms) { setTimeout(pollOffset, ms); });
    })
    .catch(function (e) {
      showError(TF('shot.err.loadFailed', { err: e }));
    });

  function applyI18n() {
    if (i18n.apply) i18n.apply(document);
    var btns = document.querySelectorAll('#bar .tool');
    for (var i = 0; i < btns.length; i++) {
      var tk = btns[i].getAttribute('data-tool');
      btns[i].title = TF('shot.tool.' + tk, { n: TOOL_NUMS[tk] });
    }
    hint.textContent = T('shot.hint');
    if (!dragging && !sel && !longMode) hint.hidden = false;
  }
  if (i18n.ready && i18n.ready.then) i18n.ready.then(applyI18n);
  else applyI18n();
})();
