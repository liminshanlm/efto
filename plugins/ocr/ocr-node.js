// ocr/ocr-node.js —— 离线 OCR 的 Node 推理实现。
//
// 写成函数再 toString 导出为源码字符串，由 efto.node.run 以 `node -e` 执行。
// 入参：process.argv[1] = JSON 字符串 { op: 'warmup' | 'ocr' | 'save', ... }
// 出参：stdout 一行 JSON（非 ASCII 字符转成 \\uXXXX，避免宿主按控制台代码页解码时乱码）。
//
// PP-OCRv6 small（det / rec）+ PP-OCRv4 cls，模型与字典放在插件根的 models/（开发期回退到
// <repo>/tools/ocr-models/）。算法与 ocr-python.js 保持一致。

function ocrMain() {
  'use strict';

  var fs = require('fs');
  var path = require('path');
  var crypto = require('crypto');

  function emit(obj) {
    var json = JSON.stringify(obj);
    var ascii = json.replace(/[\u007f-\uffff]/g, function (ch) {
      return '\\u' + ('0000' + ch.charCodeAt(0).toString(16)).slice(-4);
    });
    process.stdout.write(ascii + '\n');
    process.exit(0);
  }

  function fail(code, message) {
    emit({ ok: false, code: code, error: String(message) });
  }

  var job;
  try {
    job = JSON.parse(String(process.argv[1] || ''));
  } catch (e) {
    fail('BAD_JOB', '参数不是合法 JSON: ' + e.message);
  }
  if (!job || typeof job !== 'object') fail('BAD_JOB', '缺少任务参数');

  // 保存结果文本（独立于推理）
  if (job.op === 'save') {
    try {
      fs.mkdirSync(path.dirname(job.outPath), { recursive: true });
      fs.writeFileSync(job.outPath, String(job.text || ''), 'utf8');
      emit({ ok: true, path: job.outPath });
    } catch (e) {
      fail('SAVE_FAILED', '写文件失败: ' + e.message);
    }
  }
  if (job.op !== 'warmup' && job.op !== 'ocr') fail('BAD_JOB', '不支持的操作: ' + job.op);

  var startedAt = Date.now();

  var MODELS = [
    { file: 'PP-OCRv6_det_small.onnx', sha256: '090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f' },
    { file: 'PP-OCRv6_rec_small.onnx', sha256: '6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884' },
    { file: 'ppocrv6_dict.txt', sha256: 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d' },
    { file: 'ch_ppocr_mobile_v2.0_cls_mobile.onnx', sha256: 'e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c' },
  ];

  function isDir(p) {
    try { return fs.statSync(p).isDirectory(); } catch (e) { return false; }
  }

  function findModelsDir() {
    if (job.modelsDir) return path.resolve(process.cwd(), String(job.modelsDir));
    var cwd = process.cwd();
    var packaged = path.join(cwd, 'models');
    if (isDir(packaged)) return packaged;
    var dev = path.resolve(cwd, '..', '..', 'tools', 'ocr-models');
    if (isDir(dev)) return dev;
    return '';
  }

  function verifyModels(dir) {
    if (!dir) fail('MODEL_MISSING', '离线模型不可用：找不到模型目录（插件缺少 models/）');
    for (var i = 0; i < MODELS.length; i++) {
      var f = path.join(dir, MODELS[i].file);
      if (!fs.existsSync(f)) fail('MODEL_MISSING', '离线模型不可用：缺少 ' + MODELS[i].file);
    }
    for (var j = 0; j < MODELS.length; j++) {
      var p = path.join(dir, MODELS[j].file);
      var hash;
      try {
        hash = crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
      } catch (e) {
        fail('MODEL_MISSING', '离线模型不可用：无法读取 ' + MODELS[j].file + '（' + e.message + '）');
      }
      if (hash !== MODELS[j].sha256) {
        fail('MODEL_HASH_MISMATCH', '离线模型不可用：' + MODELS[j].file + ' 哈希不符（文件可能损坏，请重装 OCR 插件）');
      }
    }
    return dir;
  }

  // 先校验模型再加载依赖：缺模型时即使运行时没装也能点名文件。
  var modelsDir = verifyModels(findModelsDir());

  var ort, PNG, jpeg;
  try {
    ort = require('onnxruntime-node');
    PNG = require('pngjs').PNG;
    jpeg = require('jpeg-js');
  } catch (e) {
    fail('DEP_MISSING', '离线引擎缺少依赖模块：' + (e && e.message ? e.message : e) + '（请重装或更新 OCR 插件）');
  }

  var DET_MODEL = path.join(modelsDir, 'PP-OCRv6_det_small.onnx');
  var REC_MODEL = path.join(modelsDir, 'PP-OCRv6_rec_small.onnx');
  var CLS_MODEL = path.join(modelsDir, 'ch_ppocr_mobile_v2.0_cls_mobile.onnx');
  var DICT_FILE = path.join(modelsDir, 'ppocrv6_dict.txt');

  var DET_MEAN = [0.485, 0.456, 0.406];
  var DET_STD = [0.229, 0.224, 0.225];
  var HALF_MEAN = [0.5, 0.5, 0.5];
  var HALF_STD = [0.5, 0.5, 0.5];

  function decodeImage(filePath) {
    var buf;
    try {
      buf = fs.readFileSync(filePath);
    } catch (e) {
      fail('IMAGE_READ', '读取图片失败：' + e.message);
    }
    if (buf.length >= 8 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) {
      var png;
      try {
        png = PNG.sync.read(buf);
      } catch (e) {
        fail('IMAGE_DECODE', '图片解码失败：' + e.message);
      }
      return { width: png.width, height: png.height, data: png.data };
    }
    if (buf.length >= 2 && buf[0] === 0xff && buf[1] === 0xd8) {
      var jpg;
      try {
        jpg = jpeg.decode(buf, { useTArray: true, formatAsRGBA: true, maxMemoryUsageInMB: 512 });
      } catch (e) {
        fail('IMAGE_DECODE', '图片解码失败：' + e.message);
      }
      return { width: jpg.width, height: jpg.height, data: jpg.data };
    }
    fail('UNSUPPORTED_FORMAT', '不支持的图片格式：离线引擎（Node）当前仅支持 png / jpg');
  }

  function resizeImage(img, nw, nh) {
    var sw = img.width, sh = img.height, src = img.data;
    var out = new Uint8Array(nw * nh * 4);
    var xs0 = new Int32Array(nw), xs1 = new Int32Array(nw), xt = new Float32Array(nw);
    var ys0 = new Int32Array(nh), ys1 = new Int32Array(nh), yt = new Float32Array(nh);
    var x, y;
    for (x = 0; x < nw; x++) {
      var fx = (x + 0.5) * sw / nw - 0.5;
      if (fx < 0) fx = 0;
      if (fx > sw - 1) fx = sw - 1;
      var ix = Math.floor(fx);
      xs0[x] = ix;
      xs1[x] = Math.min(ix + 1, sw - 1);
      xt[x] = fx - ix;
    }
    for (y = 0; y < nh; y++) {
      var fy = (y + 0.5) * sh / nh - 0.5;
      if (fy < 0) fy = 0;
      if (fy > sh - 1) fy = sh - 1;
      var iy = Math.floor(fy);
      ys0[y] = iy;
      ys1[y] = Math.min(iy + 1, sh - 1);
      yt[y] = fy - iy;
    }
    for (y = 0; y < nh; y++) {
      var y0 = ys0[y], y1 = ys1[y], ty = yt[y];
      var row0 = y0 * sw, row1 = y1 * sw, dstRow = y * nw;
      for (x = 0; x < nw; x++) {
        var x0 = xs0[x], x1 = xs1[x], tx = xt[x];
        var i00 = (row0 + x0) * 4, i10 = (row0 + x1) * 4;
        var i01 = (row1 + x0) * 4, i11 = (row1 + x1) * 4;
        var d = (dstRow + x) * 4;
        for (var c = 0; c < 4; c++) {
          var top = src[i00 + c] * (1 - tx) + src[i10 + c] * tx;
          var bot = src[i01 + c] * (1 - tx) + src[i11 + c] * tx;
          out[d + c] = Math.round(top * (1 - ty) + bot * ty);
        }
      }
    }
    return { width: nw, height: nh, data: out };
  }

  // 双线性缩放到 dstW×dstH（画布宽 canvasW，右侧补 0），输出 NCHW 的 B,G,R 归一化平面。
  function planarFromImage(src, srcW, srcH, srcC, dstW, dstH, canvasW, mean, std) {
    var out = new Float32Array(3 * dstH * canvasW);
    var plane = dstH * canvasW;
    var xs0 = new Int32Array(dstW), xs1 = new Int32Array(dstW), xt = new Float32Array(dstW);
    var ys0 = new Int32Array(dstH), ys1 = new Int32Array(dstH), yt = new Float32Array(dstH);
    var x, y;
    for (x = 0; x < dstW; x++) {
      var fx = (x + 0.5) * srcW / dstW - 0.5;
      if (fx < 0) fx = 0;
      if (fx > srcW - 1) fx = srcW - 1;
      var ix = Math.floor(fx);
      xs0[x] = ix;
      xs1[x] = Math.min(ix + 1, srcW - 1);
      xt[x] = fx - ix;
    }
    for (y = 0; y < dstH; y++) {
      var fy = (y + 0.5) * srcH / dstH - 0.5;
      if (fy < 0) fy = 0;
      if (fy > srcH - 1) fy = srcH - 1;
      var iy = Math.floor(fy);
      ys0[y] = iy;
      ys1[y] = Math.min(iy + 1, srcH - 1);
      yt[y] = fy - iy;
    }
    for (y = 0; y < dstH; y++) {
      var y0 = ys0[y], y1 = ys1[y], ty = yt[y];
      var row0 = y0 * srcW, row1 = y1 * srcW;
      for (x = 0; x < dstW; x++) {
        var x0 = xs0[x], x1 = xs1[x], tx = xt[x];
        var i00 = (row0 + x0) * srcC, i10 = (row0 + x1) * srcC;
        var i01 = (row1 + x0) * srcC, i11 = (row1 + x1) * srcC;
        var r = (src[i00] * (1 - tx) + src[i10] * tx) * (1 - ty)
          + (src[i01] * (1 - tx) + src[i11] * tx) * ty;
        var g = (src[i00 + 1] * (1 - tx) + src[i10 + 1] * tx) * (1 - ty)
          + (src[i01 + 1] * (1 - tx) + src[i11 + 1] * tx) * ty;
        var b = (src[i00 + 2] * (1 - tx) + src[i10 + 2] * tx) * (1 - ty)
          + (src[i01 + 2] * (1 - tx) + src[i11 + 2] * tx) * ty;
        var oi = y * canvasW + x;
        out[oi] = (b / 255 - mean[0]) / std[0];
        out[plane + oi] = (g / 255 - mean[1]) / std[1];
        out[2 * plane + oi] = (r / 255 - mean[2]) / std[2];
      }
    }
    return out;
  }

  function cropRGB(img, b) {
    var x0 = Math.max(0, Math.floor(b.x));
    var y0 = Math.max(0, Math.floor(b.y));
    var x1 = Math.min(img.width, Math.ceil(b.x + b.w));
    var y1 = Math.min(img.height, Math.ceil(b.y + b.h));
    var w = x1 - x0, h = y1 - y0;
    if (w < 1 || h < 1) return null;
    var data = new Uint8Array(w * h * 3);
    for (var y = 0; y < h; y++) {
      var srcRow = ((y0 + y) * img.width + x0) * 4;
      var dstRow = y * w * 3;
      for (var x = 0; x < w; x++) {
        data[dstRow + x * 3] = img.data[srcRow + x * 4];
        data[dstRow + x * 3 + 1] = img.data[srcRow + x * 4 + 1];
        data[dstRow + x * 3 + 2] = img.data[srcRow + x * 4 + 2];
      }
    }
    return { width: w, height: h, data: data };
  }

  function rotate180(crop) {
    var w = crop.width, h = crop.height, src = crop.data;
    var out = new Uint8Array(src.length);
    for (var y = 0; y < h; y++) {
      for (var x = 0; x < w; x++) {
        var si = (y * w + x) * 3;
        var di = ((h - 1 - y) * w + (w - 1 - x)) * 3;
        out[di] = src[si];
        out[di + 1] = src[si + 1];
        out[di + 2] = src[si + 2];
      }
    }
    return { width: w, height: h, data: out };
  }

  function detPostprocess(pred, outW, outH, detW, detH, workW, workH) {
    var THRESH = 0.3, BOX_THRESH = 0.45, UNCLIP = 1.5;
    var sx = detW / outW, sy = detH / outH;
    var dx = workW / detW, dy = workH / detH;
    var visited = new Uint8Array(outW * outH);
    var stack = new Int32Array(outW * outH);
    var boxes = [];
    for (var y = 0; y < outH && boxes.length < 1000; y++) {
      for (var x = 0; x < outW && boxes.length < 1000; x++) {
        var idx = y * outW + x;
        if (visited[idx] || pred[idx] <= THRESH) continue;
        var top = 0;
        stack[top++] = idx;
        visited[idx] = 1;
        var minX = x, maxX = x, minY = y, maxY = y;
        while (top > 0) {
          var p = stack[--top];
          var py = Math.floor(p / outW);
          var px = p - py * outW;
          if (px < minX) minX = px;
          if (px > maxX) maxX = px;
          if (py < minY) minY = py;
          if (py > maxY) maxY = py;
          for (var oy = -1; oy <= 1; oy++) {
            var ny = py + oy;
            if (ny < 0 || ny >= outH) continue;
            for (var ox = -1; ox <= 1; ox++) {
              if (!ox && !oy) continue;
              var nx = px + ox;
              if (nx < 0 || nx >= outW) continue;
              var ni = ny * outW + nx;
              if (!visited[ni] && pred[ni] > THRESH) {
                visited[ni] = 1;
                stack[top++] = ni;
              }
            }
          }
        }
        var sum = 0, count = 0;
        for (var yy = minY; yy <= maxY; yy++) {
          var rb = yy * outW;
          for (var xx = minX; xx <= maxX; xx++) {
            sum += pred[rb + xx];
            count++;
          }
        }
        var score = count ? sum / count : 0;
        if (score < BOX_THRESH) continue;
        var x0 = minX * sx, y0 = minY * sy, x1 = (maxX + 1) * sx, y1 = (maxY + 1) * sy;
        var bw = x1 - x0, bh = y1 - y0;
        if (bw < 3 || bh < 3) continue;
        var expand = (bw * bh) * UNCLIP / (2 * (bw + bh));
        x0 -= expand;
        y0 -= expand;
        x1 += expand;
        y1 += expand;
        var wx0 = x0 * dx, wy0 = y0 * dy, wx1 = x1 * dx, wy1 = y1 * dy;
        if (wx0 < 0) wx0 = 0;
        if (wy0 < 0) wy0 = 0;
        if (wx1 > workW) wx1 = workW;
        if (wy1 > workH) wy1 = workH;
        if (wx1 - wx0 < 2 || wy1 - wy0 < 2) continue;
        boxes.push({ x: wx0, y: wy0, w: wx1 - wx0, h: wy1 - wy0, score: score });
      }
    }
    boxes.sort(function (a, b) {
      return (a.y + a.h / 2) - (b.y + b.h / 2) || a.x - b.x;
    });
    return boxes;
  }

  function loadChars() {
    var raw = fs.readFileSync(DICT_FILE, 'utf8').replace(/\r/g, '');
    var lines = raw.split('\n');
    while (lines.length && lines[lines.length - 1] === '') lines.pop();
    var chars = ['blank'].concat(lines);
    chars.push(' ');
    return chars;
  }

  function ctcDecode(probs, T, C, chars) {
    var prev = -1;
    var text = '';
    var sum = 0;
    var count = 0;
    for (var t = 0; t < T; t++) {
      var base = t * C;
      var best = 0;
      var bestVal = probs[base];
      for (var c = 1; c < C; c++) {
        var v = probs[base + c];
        if (v > bestVal) {
          bestVal = v;
          best = c;
        }
      }
      if (best !== 0 && best !== prev) {
        if (best < chars.length) text += chars[best];
        sum += bestVal;
        count++;
      }
      prev = best;
    }
    return { text: text, score: count ? sum / count : 0 };
  }

  async function createSessions() {
    var det = await ort.InferenceSession.create(DET_MODEL);
    var cls = await ort.InferenceSession.create(CLS_MODEL);
    var rec = await ort.InferenceSession.create(REC_MODEL);
    return { det: det, cls: cls, rec: rec };
  }

  async function releaseSessions(s) {
    try { if (s.det) await s.det.release(); } catch (e) { /* ignore */ }
    try { if (s.cls) await s.cls.release(); } catch (e) { /* ignore */ }
    try { if (s.rec) await s.rec.release(); } catch (e) { /* ignore */ }
  }

  async function clsScore(sessions, crop) {
    var data = planarFromImage(crop.data, crop.width, crop.height, 3, 192, 48, 192, HALF_MEAN, HALF_STD);
    var input = {};
    input[sessions.cls.inputNames[0]] = new ort.Tensor('float32', data, [1, 3, 48, 192]);
    var out = await sessions.cls.run(input);
    var t = out[sessions.cls.outputNames[0]];
    if (!t || !t.data || t.data.length < 2) return 0;
    return Number(t.data[1]) || 0;
  }

  async function recText(sessions, crop, chars) {
    var ratio = crop.width / Math.max(1, crop.height);
    var resizedW = Math.max(1, Math.ceil(48 * ratio));
    var imgW = Math.max(320, resizedW);
    imgW = Math.ceil(imgW / 8) * 8;
    var data = planarFromImage(crop.data, crop.width, crop.height, 3, resizedW, 48, imgW, HALF_MEAN, HALF_STD);
    var input = {};
    input[sessions.rec.inputNames[0]] = new ort.Tensor('float32', data, [1, 3, 48, imgW]);
    var out = await sessions.rec.run(input);
    var t = out[sessions.rec.outputNames[0]];
    var dims = t.dims;
    var T = dims[1];
    var C = dims[2];
    return ctcDecode(t.data, T, C, chars);
  }

  async function recognize() {
    var imagePath = typeof job.imagePath === 'string' ? job.imagePath : '';
    if (!imagePath) fail('BAD_JOB', '缺少图片路径');

    var orig = decodeImage(imagePath);
    var origW = orig.width;
    var origH = orig.height;
    var maxSide = Math.max(origW, origH);
    var downScale = 1;
    var work = orig;
    if (maxSide > 8000) {
      var scale = 4096 / maxSide;
      var nw = Math.max(1, Math.round(origW * scale));
      var nh = Math.max(1, Math.round(origH * scale));
      work = resizeImage(orig, nw, nh);
      downScale = nw / origW;
    }

    var chars = loadChars();
    var sessions = await createSessions();
    try {
      var detRatio = 1;
      if (Math.max(work.width, work.height) > 960) {
        detRatio = 960 / Math.max(work.width, work.height);
      }
      var detW = Math.max(32, Math.round(work.width * detRatio / 32) * 32);
      var detH = Math.max(32, Math.round(work.height * detRatio / 32) * 32);
      var detData = planarFromImage(work.data, work.width, work.height, 4, detW, detH, detW, DET_MEAN, DET_STD);
      var detInput = {};
      detInput[sessions.det.inputNames[0]] = new ort.Tensor('float32', detData, [1, 3, detH, detW]);
      var detOut = await sessions.det.run(detInput);
      var detTensor = detOut[sessions.det.outputNames[0]];
      var d = detTensor.dims;
      var outH = d[2];
      var outW = d[3];
      var boxes = detPostprocess(detTensor.data, outW, outH, detW, detH, work.width, work.height);

      var items = [];
      for (var i = 0; i < boxes.length; i++) {
        var crop = cropRGB(work, boxes[i]);
        if (!crop) continue;
        var angle = await clsScore(sessions, crop);
        if (angle > 0.9) crop = rotate180(crop);
        var rec = await recText(sessions, crop, chars);
        var text = String(rec.text || '').trim();
        if (!text) continue;
        items.push({
          box: {
            x: Math.round(boxes[i].x / downScale),
            y: Math.round(boxes[i].y / downScale),
            w: Math.round(boxes[i].w / downScale),
            h: Math.round(boxes[i].h / downScale),
          },
          text: text,
          score: Math.round(rec.score * 1000) / 1000,
        });
      }
      emit({
        ok: true,
        runtime: 'node',
        items: items,
        image: { width: origW, height: origH },
        elapsedMs: Date.now() - startedAt,
      });
    } finally {
      await releaseSessions(sessions);
    }
  }

  (async function () {
    try {
      if (job.op === 'warmup') {
        var sessions = await createSessions();
        await releaseSessions(sessions);
        emit({ ok: true, runtime: 'node', warmupMs: Date.now() - startedAt });
        return;
      }
      await recognize();
    } catch (e) {
      fail('INTERNAL', '离线推理失败：' + (e && e.message ? e.message : e));
    }
  })();
}

exports.SOURCE = '(' + ocrMain.toString() + ')();';
