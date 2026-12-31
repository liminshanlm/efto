'use strict';

var SYSTEM_PROMPT =
  '你是运行在 efto 启动器里的 AI 助手。回答准确、简洁，需要展开时用 Markdown。' +
  '不确定的内容要说明，不要编造。';

function errorText(e) {
  if (!e) return '未知错误';
  if (typeof e === 'string') return e;
  return e.message || String(e);
}

var activeTurn = null;

function stopAgent() {
  if (!activeTurn) return;
  activeTurn.stopped = true;
  efto.terminal.stop(activeTurn.session.id);
  activeTurn = null;
}

efto.onUiClosed(stopAgent);

async function askAgent(data) {
  var turn = { stopped: false };
  try {
    if (activeTurn) throw Error('已有 Agent 正在运行');
    var last = data.messages[data.messages.length - 1];
    turn.session = efto.terminal.begin(last && last.role === 'user' ? last.content : '', data.localFiles || []);
    turn.id = data.id;
    activeTurn = turn;
    var content = await require('./agent').run(efto, data, turn);
    if (!turn.stopped) efto.ipcMessage('done', { id: data.id, content: content, checkpoint: turn.checkpoint });
  } catch (e) {
    if (!turn.stopped) efto.ipcMessage('error', { id: data.id, message: errorText(e) });
  } finally {
    if (activeTurn === turn) {
      activeTurn = null;
      efto.terminal.stop(turn.session.id);
    }
  }
}

// 页面在监听器与历史就绪后拉取，冷启动时即使通知先到也不会漏发。
var searches = [];
efto.onPluginEnter(function (action) {
  efto.showUI({ title: 'AI 对话', width: 980, height: 680 });
  var payload = action && typeof action.payload === 'string' ? action.payload.trim() : '';
  if (payload && action.code === 'ai-search') {
    searches.push(payload);
    efto.ipcMessage('searchAvailable', {});
  } else if (payload) {
    efto.ipcMessage('prefill', { text: payload });
  }
});

efto.onMainMessage(function (msg) {
  var name = msg && msg.name;
  var data = (msg && msg.data) || {};

  if (name === 'takeSearch') {
    if (searches.length) efto.ipcMessage('questions', searches.splice(0));
    return;
  }

  if (name === 'init') {
    stopAgent();
    // 授权未通过时 efto.ai.models() 会抛出明确原因（例如权限 network 尚未授权），
    // 这里必须把原因带给 UI，不能让空下拉代替失败原因。
    try {
      efto.ipcMessage('models', efto.ai.models());
    } catch (e) {
      efto.ipcMessage('models', { models: [], default: '', error: errorText(e) });
    }
    return;
  }

  if (name === 'stop' && activeTurn && data.id === activeTurn.id) {
    stopAgent();
    return;
  }

  if (name === 'ask') {
    var id = data.id;
    var messages = data.messages;
    if (!id || !Array.isArray(messages) || messages.length === 0) {
      efto.ipcMessage('error', { id: id || '', message: '请求缺少 messages' });
      return;
    }
    if (data.agent === true) {
      askAgent(data);
      return;
    }
    var options = {
      messages: [{ role: 'system', content: SYSTEM_PROMPT }].concat(messages),
      temperature: 0.7,
      timeoutSecs: 300,
      onDelta: function (delta) {
        efto.ipcMessage('delta', {
          id: id,
          text: delta.text || '',
          reasoning: delta.reasoning || ''
        });
      }
    };
    if (data.model) options.model = data.model;
    try {
      efto.ai.chat(options).then(function (res) {
        efto.ipcMessage('done', {
          id: id,
          content: res.content || '',
          reasoning: res.reasoning || '',
          model: res.modelName || res.model || '',
          usage: res.usage || null,
          serverToolCalls: res.serverToolCalls || null,
          annotations: res.annotations || null
        });
      }).catch(function (e) {
        efto.ipcMessage('error', { id: id, message: errorText(e) });
      });
    } catch (e) {
      efto.ipcMessage('error', { id: id, message: errorText(e) });
    }
    return;
  }

  // 文档 OCR：UI 只给路径，文件字节与密钥都留在宿主侧
  if (name === 'ocr') {
    var ocrPaths = Array.isArray(data.paths) ? data.paths : [];
    for (var k = 0; k < ocrPaths.length; k++) {
      (function (path) {
        var fileName = path.split(/[\\/]/).pop();
        efto.ai.ocr({ path: path }).then(function (res) {
          var text = (res.pages || []).map(function (p) { return p.text || ''; }).join('\n\n').trim();
          if (!text) {
            efto.ipcMessage('ocr', { id: data.id, path: path, ok: false, error: '没有识别出文字' });
            return;
          }
          efto.ipcMessage('ocr', {
            id: data.id,
            path: path,
            ok: true,
            name: fileName,
            pageCount: res.pageCount || (res.pages || []).length,
            text: text
          });
        }).catch(function (e) {
          efto.ipcMessage('ocr', { id: data.id, path: path, ok: false, error: errorText(e) });
        });
      })(ocrPaths[k]);
    }
    return;
  }

  // 选中图片后由 main 读盘做预览（UI 侧拿不到文件字节）
  if (name === 'preview') {
    var paths = Array.isArray(data.paths) ? data.paths : [];
    var items = [];
    for (var i = 0; i < paths.length; i++) {
      var path = paths[i];
      var item = { path: path, preview: '' };
      try {
        item.preview = efto.imagePreview(path);
      } catch (e) {
        item.error = errorText(e);
      }
      items.push(item);
    }
    efto.ipcMessage('previews', { id: data.id, items: items });
    return;
  }

  if (name === 'paste-image') {
    var pasted = '';
    try {
      pasted = efto.pasteImage();
    } catch (e) {
      efto.ipcMessage('paste-image', { path: '', error: errorText(e) });
      return;
    }
    if (!pasted) {
      efto.ipcMessage('paste-image', { path: '' });
      return;
    }
    if (data.local) {
      efto.ipcMessage('paste-image', {path: pasted, local: true});
      return;
    }
    var preview = '';
    try {
      preview = efto.imagePreview(pasted);
    } catch (e) {
      efto.ipcMessage('paste-image', { path: '', error: errorText(e) });
      return;
    }
    efto.ipcMessage('paste-image', { path: pasted, preview: preview });
  }
});
