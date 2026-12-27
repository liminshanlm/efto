// ocr/main.js —— efto 插件主进程（内嵌 V8：无 Node、无 DOM、无 fetch）。
//
// 引擎三态：local（离线 PP-OCR，走 efto.node.run / efto.python.run，模型随插件分发）、
// model（设置 → 模型 里配置的支持图片输入的模型，efto.ai.chat）、auto（本地优先，否则模型）。
// 选择存插件 efto.kv 键 ocr.engine，不写宿主 settings。
//
// 数据流：UI(选图/拖图/粘贴) --ipcMessage--> main --离线引擎或 efto.ai.chat--> 结果回 UI
// 剪贴板图片由宿主落成临时 PNG（efto.pasteImage），main 拿路径后与选图走同一条流程。

'use strict';

var offlineLib = require('./offline.js');
var OcrTable = require('./table.js');

var MODES = {
  text: {
    label: '文字',
    system: '你是 OCR 引擎。只输出从图片里识别出的文字，保持原有换行与段落。'
      + '不要解释、不要补全、不要使用 markdown 代码块。看不清的字用 □ 代替。',
    ask: '识别这张图片里的全部文字。',
  },
  table: {
    label: '表格',
    system: '你是表格识别引擎。把图片里的表格转成 CSV：第一行为表头，逗号分隔，'
      + '单元格内的逗号与换行用双引号包裹。只输出 CSV，不要解释，不要 markdown 代码块。',
    ask: '识别这张图片里的表格，输出 CSV。',
  },
  formula: {
    label: '公式',
    system: '你是公式识别引擎。把图片里的公式转成 LaTeX。'
      + '只输出 LaTeX 源码，不要 $ 或 $$ 包裹，不要解释，不要 markdown 代码块。',
    ask: '识别这张图片里的公式，输出 LaTeX。',
  },
};

var state = {
  ready: false,
  busy: false,
  modelName: '',
  file: '',
  preview: '',
  mode: 'text',
  status: '',
  error: '',
  result: '',
  nextBusy: false,
  nextError: '',
  nextInfo: '',
  engineMode: '',
  engine: 'model',
  localRuntime: '',
  localAvailable: false,
  engineHint: '',
  warmupMs: 0,
};

var runner = null;
var engineGen = 0;
var engineReady = Promise.resolve();
// 下一步提交：记录上次成功提交的文本与时间，避免重复点击重复 offer；
// 同一文本只做短时去重（过期后用户可以再次提交，新 offer 会替换旧引用）。
var NEXT_STEP_DEDUPE_MS = 1500;
var MAX_OFFER_BYTES = 1024 * 1024;
var nextOfferedText = '';
var nextOfferedAt = 0;

function errText(e) {
  return (e && e.message) ? e.message : String(e);
}

// 宿主按 UTF-8 字节数判 1 MiB 上限；内嵌 V8 不保证有 TextEncoder，这里手算。
function utf8Len(s) {
  var n = 0;
  for (var i = 0; i < s.length; i++) {
    var c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xD800 && c <= 0xDBFF && i + 1 < s.length) {
      var d = s.charCodeAt(i + 1);
      if (d >= 0xDC00 && d <= 0xDFFF) { n += 4; i++; }
      else n += 3;
    } else n += 3;
  }
  return n;
}

function resetNextStep() {
  state.nextBusy = false;
  state.nextError = '';
  state.nextInfo = '';
  nextOfferedText = '';
  nextOfferedAt = 0;
}

// 「下一步」：把当前可见的识别文本交给宿主，只提交文本（不带图片路径）。
function offerNextStep(raw) {
  if (state.busy || state.nextBusy) return;
  var text = String(raw == null ? '' : raw).trim();
  state.nextError = '';
  state.nextInfo = '';
  if (!text) {
    state.nextError = '没有可继续处理的识别结果：先完成一次识别再点「下一步」';
    push();
    return;
  }
  if (text === nextOfferedText && Date.now() - nextOfferedAt < NEXT_STEP_DEDUPE_MS) {
    state.nextInfo = '本次识别结果已提交，请在下一步菜单里选择接收方';
    push();
    return;
  }
  var bytes = utf8Len(text);
  if (bytes > MAX_OFFER_BYTES) {
    state.nextError = '识别结果过长（' + bytes + ' 字节，上限 ' + MAX_OFFER_BYTES
      + ' 字节 / 1 MiB），无法继续：请缩短内容后重试';
    console.error('下一步提交失败：内容过长 bytes=' + bytes);
    push();
    return;
  }
  state.nextBusy = true;
  push();
  try {
    var res = efto.pipeline.offer({ type: 'text', text: text, label: 'OCR 结果' });
    state.nextBusy = false;
    nextOfferedText = text;
    efto.output([{ title: 'OCR 识别结果', subtitle: 'Tab · 下一步', copy: text, offerId: res.id, openNext: true }]);
    nextOfferedAt = Date.now();
    state.nextInfo = '已提交下一步（引用 ' + (res && res.id != null ? res.id : '?')
      + '）：请在 60 秒内从下一步菜单里选择接收方';
    // 正文不进日志：只写 id 与长度
    console.log('下一步提交：offer id=' + (res && res.id != null ? res.id : '?') + ' bytes=' + bytes);
  } catch (e) {
    state.nextBusy = false;
    var msg = errText(e);
    if (msg.indexOf('设置 → 插件') < 0 && (/权限/.test(msg) || /context/i.test(msg))) {
      msg += '\n请到 设置 → 插件 确认 OCR 插件（ocr）的 context 权限';
    }
    state.nextError = msg;
    console.error('下一步提交失败：' + msg);
  }
  push();
}

// 表格/公式偶尔仍被模型套一层 ```csv / ```latex，去掉外层围栏。
function stripFence(text) {
  var s = String(text || '').trim();
  var m = s.match(/^```[a-zA-Z]*\s*\r?\n([\s\S]*?)\r?\n?```$/);
  return m ? m[1].trim() : s;
}

// 当前生效的模型名（仅用于显示；真正用哪个由 efto.ai.chat 的宿主侧决定）。
function modelLabel() {
  try {
    var info = efto.ai.models();
    var list = (info && info.models) || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i].id === info.default && list[i].name) return list[i].name;
    }
    return list.length && list[0].name ? list[0].name : '';
  } catch (e) {
    return '';
  }
}

function push() {
  try {
    efto.ipcMessage('state', state);
  } catch (e) {
    // UI 未就绪时宿主会排队
  }
}

function storedEngine() {
  try {
    if (efto.kv && typeof efto.kv.get === 'function') {
      return offlineLib.normalizeEngine(efto.kv.get(offlineLib.ENGINE_KEY));
    }
  } catch (e) {
    // 读不到偏好时按默认值处理
  }
  return '';
}

function applyEngine(mode, localRuntime) {
  var resolved = offlineLib.resolveEngine(mode, localRuntime);
  state.engineMode = resolved.mode;
  state.engine = resolved.effective;
  state.localRuntime = localRuntime || '';
  state.localAvailable = !!localRuntime;
  state.engineHint = state.localAvailable ? '' : offlineLib.ENGINE_HINT;
}

// 重新探测解释器并恢复引擎偏好；返回 Promise，doOcr 等它完成后再决定走哪条路。
function setupEngine() {
  engineGen++;
  var gen = engineGen;
  var saved = storedEngine();
  var r = offlineLib.createOffline(efto);
  runner = r;
  return r.probe().then(function (p) {
    if (gen !== engineGen) return;
    applyEngine(saved, p && p.localRuntime ? p.localRuntime : '');
    push();
  }, function () {
    if (gen !== engineGen) return;
    applyEngine(saved, '');
    push();
  });
}

function runModel(file) {
  var mode = MODES[state.mode] || MODES.text;

  efto.ai.chat({
    messages: [
      { role: 'system', content: mode.system },
      {
        role: 'user',
        content: [
          { type: 'text', text: mode.ask },
          { type: 'image', path: file },
        ],
      },
    ],
    temperature: 0,
  }).then(function (res) {
    state.busy = false;
    state.status = '识别完成';
    var text = String((res && res.content) || '').trim();
    if (state.mode !== 'text') text = stripFence(text);
    state.result = text;
    if (!state.result) state.error = '模型返回了空内容，请换个更清晰的图片重试';
    // CLI（cli plugin-run）只抓日志与 output，这里补一条便于无 GUI 时验证
    console.log('OCR 完成：字符数=' + state.result.length);
    push();
  }, function (e) {
    state.busy = false;
    state.status = '';
    state.error = errText(e);
    if (state.error.indexOf('未配置模型') >= 0) {
      state.error += '\n请到 设置 → 模型 添加模型并设为默认（需支持图片输入）。';
    }
    console.error('OCR 识别失败');
    push();
  });
}

function runLocal(file, gen) {
  var runtime = state.localRuntime;
  var mode = state.mode;
  var r = runner;
  if (!r) {
    state.busy = false;
    state.status = '';
    state.error = '离线引擎尚未就绪，请重试';
    push();
    return;
  }

  r.recognize(runtime, { imagePath: file, mode: mode }).then(function (res) {
    if (gen !== engineGen) return;
    state.busy = false;
    var items = (res && res.items) || [];
    var text = mode === 'table' ? OcrTable.toTSV(items) : OcrTable.toText(items);
    var coldStartMs = res && typeof res.coldStartMs === 'number' ? res.coldStartMs : 0;
    if (coldStartMs > 0) {
      state.warmupMs = coldStartMs;
      console.log('离线冷启动：' + coldStartMs + ' ms（' + offlineLib.runtimeLabel(runtime)
        + ' 预热 ' + (Number(res.warmupMs) || 0) + ' ms）');
    }
    state.error = '';
    if (!text) {
      state.result = '';
      state.status = '未识别到文字';
      console.log('OCR 完成：未识别到文字');
      push();
      return;
    }
    state.result = text;
    var ms = res && typeof res.clientMs === 'number' ? res.clientMs : 0;
    state.status = '识别完成 · 离线 ' + ms + ' ms'
      + (coldStartMs > 0 ? '（冷启动 ' + coldStartMs + ' ms）' : '');
    console.log('OCR 完成：字符数=' + state.result.length);
    push();
  }, function (e) {
    if (gen !== engineGen) return;
    state.busy = false;
    state.status = '';
    state.error = errText(e);
    console.error('OCR 识别失败');
    push();
  });
}

function failLocal(message) {
  state.busy = false;
  state.status = '';
  state.error = message;
  console.error('OCR 识别失败');
  push();
}

function doOcr(file) {
  if (state.busy) {
    state.status = '正在识别…';
    push();
    return;
  }

  state.busy = true;
  state.error = '';
  state.result = '';
  resetNextStep();
  state.file = file;
  state.status = '正在识别…';
  state.warmupMs = 0;
  // 左侧预览：大图由宿主缩到 640px 再回传 data URL；失败不影响识别
  try {
    state.preview = String(efto.imagePreview(file) || '');
  } catch (e) {
    state.preview = '';
    console.warn('预览失败：' + errText(e));
  }
  push();

  var gen = engineGen;
  engineReady.then(function () {
    if (gen !== engineGen) return;
    var resolved = offlineLib.resolveEngine(state.engineMode, state.localRuntime);
    state.engine = resolved.effective;
    if (resolved.effective === 'local') {
      if (!state.localRuntime) {
        failLocal('离线识别不可用：未配置 Node.js / Python 运行环境。'
          + '请到 设置 → 运行时 填写解释器路径并点「检测」，或切换到「模型」引擎。');
        return;
      }
      if (state.mode === 'formula') {
        failLocal('公式识别需要模型：请切换引擎到「模型」后重试');
        return;
      }
      runLocal(file, gen);
      return;
    }
    runModel(file);
  });
}

function saveResult(text) {
  var ext = state.mode === 'table' ? '.csv' : state.mode === 'formula' ? '.tex' : '.txt';
  var dir = efto.getPathByName('downloads');
  // 用 / 拼接：Node fs 在 Windows 同样接受，避免硬编码 \ 在 macOS 拼出带反斜杠的畸形文件名
  var outPath = String(dir).replace(/[\\\/]+$/, '') + '/OCR_' + Date.now() + ext;
  var runtime = state.localRuntime === 'python' ? 'python' : 'node';
  var r = runner || offlineLib.createOffline(efto);
  r.save(runtime, outPath, text).then(function (out) {
    state.status = '已保存到 ' + out.path;
    state.error = '';
    push();
    efto.shellShowItemInFolder(out.path);
  }, function (e) {
    var m2 = errText(e);
    if (m2.indexOf('设置 → 运行时') < 0 && (m2.indexOf('未配置') >= 0 || m2.indexOf('运行时') >= 0)) {
      m2 += '\n保存需要 Node.js 或 Python：请到 设置 → 运行时 填写解释器路径并点「检测」。';
    }
    state.error = m2;
    push();
  });
}

efto.onPluginEnter(function (info) {
  state.busy = false;
  state.error = '';
  state.result = '';
  resetNextStep();
  state.file = '';
  state.preview = '';
  state.status = '';
  state.mode = 'text';
  state.modelName = modelLabel();
  state.engineMode = '';
  state.engine = 'model';
  state.localRuntime = '';
  state.localAvailable = false;
  state.engineHint = '';
  state.warmupMs = 0;
  state.ready = true;

  engineReady = setupEngine();
  efto.showUI({ title: 'OCR 文字识别', width: 820, height: 640 });

  // 关键字后面的输入可以带模式前缀和图片路径，例如 "ocr 表格 D:\a.png"
  var payload = info && typeof info.payload === 'string' ? info.payload.trim() : '';
  var modeMap = { '文字': 'text', '表格': 'table', '公式': 'formula' };
  var file = payload;
  var m = payload.match(/^(文字|表格|公式)\s+(.+)$/);
  if (m) {
    state.mode = modeMap[m[1]] || 'text';
    file = m[2].trim();
  }

  if (file && /\.(png|jpe?g|webp|gif|bmp)$/i.test(file)) {
    state.file = file;
    doOcr(file);
  } else {
    // UI 未就绪时先排队，showUI 之后再补推一次
    setTimeout(function () { push(); }, 120);
  }
});

efto.onMainMessage(function (msg) {
  var name = msg && msg.name;
  var data = (msg && msg.data) || {};

  if (name === 'init') {
    push();
    return;
  }

  if (name === 'pick-image') {
    var path = typeof data.path === 'string' ? data.path.trim() : '';
    if (!path) {
      state.error = '没有拿到图片路径';
      push();
      return;
    }
    if (data.mode && MODES[data.mode]) state.mode = data.mode;
    doOcr(path);
    return;
  }

  if (name === 'paste-image') {
    var imgPath = '';
    try {
      imgPath = String(efto.pasteImage() || '');
    } catch (e) {
      state.error = errText(e);
      push();
      return;
    }
    if (!imgPath) {
      state.error = '剪贴板里没有图片：先截图或复制一张图再粘贴';
      push();
      return;
    }
    doOcr(imgPath);
    return;
  }

  if (name === 'retry') {
    if (state.file) doOcr(state.file);
    return;
  }

  if (name === 'copy') {
    var t = String(data.text || '');
    if (t) efto.copyText(t);
    return;
  }

  if (name === 'save-result') {
    var text = String(data.text || '');
    if (!text) {
      state.error = '没有可保存的内容';
      push();
      return;
    }
    saveResult(text);
    return;
  }

  if (name === 'next-step') {
    // 用户主动点击「下一步」才提交；以界面当前可见文本为准（data.text 可缺省）
    offerNextStep(typeof data.text === 'string' ? data.text : state.result);
    return;
  }

  if (name === 'set-engine') {
    if (state.busy) {
      state.status = '正在识别…';
      push();
      return;
    }
    var want = String(data.engine || '');
    if (!offlineLib.isEngine(want)) {
      state.error = '不支持的引擎选项：' + want;
      push();
      return;
    }
    if (want === 'local' && !state.localAvailable) {
      state.error = offlineLib.ENGINE_HINT;
      push();
      return;
    }
    try {
      if (efto.kv && typeof efto.kv.set === 'function') {
        efto.kv.set(offlineLib.ENGINE_KEY, want);
      }
    } catch (e) {
      state.error = '保存引擎设置失败：' + errText(e);
      push();
      return;
    }
    var resolved = offlineLib.resolveEngine(want, state.localRuntime);
    state.engineMode = resolved.mode;
    state.engine = resolved.effective;
    state.error = '';
    state.status = '';
    if (state.engine === 'local' && state.mode === 'formula') {
      state.mode = 'text';
      state.result = '';
    }
    push();
    return;
  }

  if (name === 'reset') {
    if (state.busy) return;
    state.error = '';
    state.result = '';
    state.file = '';
    state.preview = '';
    state.status = '';
    state.warmupMs = 0;
    resetNextStep();
    push();
    return;
  }

  if (name === 'open-external') {
    var u = String(data.url || '');
    if (u) efto.openExternal(u);
    return;
  }
});

efto.onUiClosed(function () {
  state.ready = false;
});
