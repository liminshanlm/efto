// ocr/offline.js —— 离线 OCR 的引擎选择、脚本拼装、结果解析与错误归类。
//
// 纯逻辑部分（resolveEngine / buildRunOptions / interpretResult / classifyRejection）
// 可直接被 Node 单测覆盖；createOffline(eftoApi) 负责与宿主 runtime.run 交互。
// 推理代码不在宿主里，由 efto.node.run / efto.python.run 以 node -e / python -c 拉起，
// cwd 固定为插件根目录（见 crates/app/src/host.rs）。

'use strict';

var nodeScript = require('./ocr-node.js');
var pythonScript = require('./ocr-python.js');

var ENGINE_KEY = 'ocr.engine';
var TIMEOUT_MS = 60000;
var PROBE_TIMEOUT_MS = 5000;
var ENGINE_HINT = '离线识别不可用（需在 设置 → 运行时 配置 Node 或 Python）';

function isEngine(value) {
  return value === 'auto' || value === 'local' || value === 'model';
}

function normalizeEngine(raw) {
  return isEngine(raw) ? raw : '';
}

// mode 是用户选择（未存过时按解释器是否可用给默认），effective 是本次真正使用的引擎。
// 显式存了 local 但解释器不可用时 effective 仍是 local：由调用方明确报错，不静默改走模型。
function resolveEngine(stored, localRuntime) {
  var saved = normalizeEngine(stored);
  var mode = saved || (localRuntime ? 'local' : 'model');
  var effective;
  if (mode === 'model') effective = 'model';
  else if (mode === 'local') effective = 'local';
  else effective = localRuntime ? 'local' : 'model';
  return { mode: mode, effective: effective };
}

function runtimeLabel(runtime) {
  return runtime === 'python' ? 'Python' : 'Node.js';
}

function scriptSource(runtime) {
  return runtime === 'python' ? pythonScript.SOURCE : nodeScript.SOURCE;
}

function buildRunOptions(runtime, job) {
  if (runtime !== 'node' && runtime !== 'python') {
    throw new Error('不支持的运行时: ' + runtime);
  }
  return {
    code: scriptSource(runtime),
    args: [JSON.stringify(job || {})],
    timeoutMs: TIMEOUT_MS,
  };
}

function tailText(text, max) {
  var s = String(text == null ? '' : text);
  var limit = max || 300;
  if (s.length <= limit) return s;
  return s.slice(s.length - limit);
}

function parseStdout(stdout) {
  var text = String(stdout == null ? '' : stdout).replace(/\r/g, '');
  var lines = text.split('\n');
  for (var i = lines.length - 1; i >= 0; i--) {
    var line = lines[i].trim();
    if (!line) continue;
    try {
      var obj = JSON.parse(line);
      if (obj && typeof obj === 'object') return obj;
    } catch (e) {
      // 继续往前找
    }
  }
  return null;
}

// runtime_capability 在脚本非零退出时仍返回 ok:true（res.ok 只表示跑起来了），
// 所以先看退出码与 stderr，再看 stdout 末尾的 JSON。
function interpretResult(res, runtime) {
  if (!res) {
    return { ok: false, code: 'RUNTIME_ERROR', error: '离线引擎没有返回结果' };
  }
  var stderrTail = tailText(res.stderr || '', 300);
  if (typeof res.code === 'number' && res.code !== 0) {
    return {
      ok: false,
      code: 'CRASH',
      error: '离线引擎异常退出（退出码 ' + res.code + '）' + (stderrTail ? '：' + stderrTail : ''),
    };
  }
  var parsed = parseStdout(res.stdout);
  if (!parsed) {
    return {
      ok: false,
      code: 'BAD_OUTPUT',
      error: '离线引擎输出无法解析' + (stderrTail ? '：' + stderrTail : ''),
    };
  }
  if (parsed.ok === true) return parsed;
  return {
    ok: false,
    code: parsed.code || 'SCRIPT_ERROR',
    error: String(parsed.error || '离线引擎返回错误'),
  };
}

function classifyRejection(err, runtime) {
  var msg = String(err && err.message ? err.message : err || '');
  if (/超时|timed out|timeout/i.test(msg)) {
    return { code: 'TIMEOUT', error: '识别超时（超过 60 秒），请重试或换更小的图片' };
  }
  if (/未配置|not configured/i.test(msg)) {
    return {
      code: 'NO_RUNTIME',
      error: '未配置 ' + runtimeLabel(runtime) + ' 运行环境：离线识别需要在 设置 → 运行时 配置解释器，或切换到模型模式',
    };
  }
  return { code: 'RUNTIME_ERROR', error: '离线引擎执行失败：' + tailText(msg, 300) };
}

function createOffline(eftoApi) {
  var probeCache = null;
  var warmed = {};
  var generation = 0;

  function runRaw(runtime, job, timeoutMs) {
    var opts = buildRunOptions(runtime, job);
    if (timeoutMs) opts.timeoutMs = Math.min(timeoutMs, TIMEOUT_MS);
    var api = runtime === 'python' ? eftoApi.python : eftoApi.node;
    return Promise.resolve(api.run(opts)).then(function (res) {
      var parsed = interpretResult(res, runtime);
      if (!parsed.ok) {
        var e = new Error(parsed.error);
        e.code = parsed.code;
        throw e;
      }
      return parsed;
    }, function (err) {
      var c = classifyRejection(err, runtime);
      var e2 = new Error(c.error);
      e2.code = c.code;
      throw e2;
    });
  }

  function probeOne(runtime) {
    var api = runtime === 'python' ? eftoApi.python : eftoApi.node;
    if (!api || typeof api.run !== 'function') return Promise.resolve(false);
    var code = runtime === 'python' ? 'import sys; sys.stdout.write("ok")' : 'process.stdout.write("ok")';
    return Promise.resolve(api.run({ code: code, timeoutMs: PROBE_TIMEOUT_MS })).then(function (res) {
      return !!(res && res.ok && res.code === 0 && String(res.stdout || '').indexOf('ok') >= 0);
    }, function () {
      return false;
    });
  }

  function probe() {
    if (probeCache) return Promise.resolve(probeCache);
    return Promise.all([probeOne('node'), probeOne('python')]).then(function (arr) {
      var localRuntime = arr[0] ? 'node' : (arr[1] ? 'python' : '');
      probeCache = { node: arr[0], python: arr[1], localRuntime: localRuntime };
      return probeCache;
    });
  }

  function reset() {
    generation++;
    probeCache = null;
    warmed = {};
  }

  function warmup(runtime) {
    if (warmed[runtime]) {
      var cached = warmed[runtime];
      return Promise.resolve({
        runtime: cached.runtime,
        coldStartMs: cached.coldStartMs,
        warmupMs: cached.warmupMs,
        fresh: false,
      });
    }
    var gen = generation;
    var started = Date.now();
    return runRaw(runtime, { op: 'warmup' }, TIMEOUT_MS).then(function (res) {
      var info = {
        runtime: runtime,
        coldStartMs: Date.now() - started,
        warmupMs: Number(res.warmupMs) || 0,
        fresh: true,
      };
      if (gen === generation) warmed[runtime] = info;
      return info;
    });
  }

  function recognize(runtime, job) {
    return warmup(runtime).then(function (info) {
      var started = Date.now();
      var payload = { op: 'ocr', imagePath: job.imagePath, mode: job.mode || 'text' };
      if (job.modelsDir) payload.modelsDir = job.modelsDir;
      return runRaw(runtime, payload, TIMEOUT_MS).then(function (res) {
        res.clientMs = Date.now() - started;
        // 只有本次真正做了预热才回传冷启动耗时；已缓存时返回 0，避免重复记录。
        res.coldStartMs = info.fresh ? info.coldStartMs : 0;
        res.warmupMs = info.warmupMs || 0;
        return res;
      });
    });
  }

  return {
    probe: probe,
    reset: reset,
    warmup: warmup,
    recognize: recognize,
    save: function (runtime, outPath, text) {
      var opts = buildRunOptions(runtime, { op: 'save', outPath: outPath, text: text });
      opts.timeoutMs = 15000;
      var api = runtime === 'python' ? eftoApi.python : eftoApi.node;
      return Promise.resolve(api.run(opts)).then(function (res) {
        var parsed = interpretResult(res, runtime);
        if (!parsed.ok) {
          var e = new Error(parsed.error);
          e.code = parsed.code;
          throw e;
        }
        return parsed;
      }, function (err) {
        var c = classifyRejection(err, runtime);
        var e2 = new Error(c.error);
        e2.code = c.code;
        throw e2;
      });
    },
  };
}

module.exports = {
  ENGINE_KEY: ENGINE_KEY,
  TIMEOUT_MS: TIMEOUT_MS,
  PROBE_TIMEOUT_MS: PROBE_TIMEOUT_MS,
  ENGINE_HINT: ENGINE_HINT,
  isEngine: isEngine,
  normalizeEngine: normalizeEngine,
  resolveEngine: resolveEngine,
  runtimeLabel: runtimeLabel,
  buildRunOptions: buildRunOptions,
  parseStdout: parseStdout,
  interpretResult: interpretResult,
  classifyRejection: classifyRejection,
  tailText: tailText,
  createOffline: createOffline,
};
