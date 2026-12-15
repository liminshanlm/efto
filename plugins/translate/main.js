// translate/main.js —— 原生插件（无 UI）：把关键字后的文本交给默认模型翻译。
//
// 用法：搜索框输入 “翻译 hello” / “fy 你好世界” 回车；或选中文字后按划词翻译热键。
// 模型配置在 设置 → 模型；这里不接触 base_url / api_key（宿主只接受设置里的模型）。
//
// 结果分两种形态（模型按输入自动判断）：
// - 单词/短语 → 词典卡片：音标、词性、英英释义、多个中文义项、2~3 个双语例句；
// - 句子/段落 → 自然译文 + 原文 + 少量难点注释。
// 每行都可以单击复制，展示形态参考主流词典（如 chat 的词典条目）。
//
// 提示词按"用户拿这段文字要干什么"写，不按语言学分类写：判据必须是模型能从输入
// 直接验证的，不能要求它先判断"这个词有没有词典条目"——那是查不到的语言学结论。

'use strict';

var SYSTEM_PROMPT = [
  '你是给中文用户用的翻译器。用户唯一的目标是：看懂这段文字，并把结果直接拿走用。',
  '只输出一个 JSON 对象：不要 markdown 代码块，不要注释，不要任何前后解释。',
  '',
  '【先判断用户拿这段文字要干什么】',
  'kind="word"：用户想查一个词或固定搭配的意思（chat、take off、画蛇添足）。',
  'kind="sentence"：用户在读一句话或一段话，想要它的译文（你好世界、今天好热啊、Thank you very much）。',
  '判定规则，按顺序套用，命中即停：',
  '1) 只有一个英文单词、或只有 1~2 个中文字 → word（哪怕它是问候语：用户查 hello、你好 时要的是音标和例句）。',
  '2) 有句末标点（。！？.!?）、有逗号或分号、有换行、有两个以上分句 → sentence。',
  '3) 英文 3 个词以上、中文 5 个字以上 → sentence。',
  '4) 是完整可独立使用的成句表达——问候、寒暄、口号、标语、感叹、祝福（你好世界、早上好、节约用水、Thank you）→ sentence。',
  '5) 其余情况（成语、术语、名词/动词/形容词及其搭配）→ word。',
  '这些规则必须与你的输出一致：规则判成 sentence 就绝不能输出 word。',
  '',
  '【kind="word"：词典卡片】',
  '{"kind":"word","headword":"...","phonetic_uk":"...","phonetic_us":"...","part_of_speech":"...","definition_en":"...","meanings_zh":["...","..."],"examples":[{"en":"...","zh":"..."}]}',
  '- headword：词典原形。输入是变形就还原（went → go）；输入是中文词就给最贴切的英文对应词。',
  '- phonetic_uk / phonetic_us：标准国际音标，带斜杠。英式美式相同只填 phonetic_uk，另一项留空字符串。',
  '- part_of_speech：小写英文缩写，noun / verb / adj / adv / prep / phrase 等，只给最常用的一两个，用逗号分隔。',
  '- definition_en：一句学习者词典风格的英文释义，点出用法或常见搭配，全英文。',
  '- meanings_zh：2~4 条按常用度排序的中文义项，每条点出语境差异，不要同义反复。',
  '- examples：2~3 个真实自然的双语例句，覆盖不同搭配或词性（chat to / chat with / have a chat），不要教科书腔，不要生造。',
  '',
  '【kind="sentence"：自然译文】',
  '{"kind":"sentence","translation":"...","key_points":["..."]}',
  '译文要满足这四条，缺一条就是没做完：',
  '1) 信息完整：原文说的都在，不省略限定条件、数字、否定和转折。',
  '2) 语域一致：原文正式就正式，口语就口语；疑问还是陈述、客气还是强硬，译文必须一样。',
  '3) 不加不改：不补原文没有的信息，不替作者下结论，不加解释性扩写。',
  '4) 读起来是目标语言里正常人会说的话，不是原文的逐词替换。',
  '另外：多句输入保留原有分句与句数；人名、品牌、机构、术语按通行译法，无通行译法保持原样。',
  'translation 只放译文本身，不加引号、不复述原文、不带"译文："这类前缀。',
  'key_points：0~3 条简短注释，只在确实影响理解时给（习语、语气反差、易错点、文化背景），没有就给空数组。',
  '',
  '【不确定就不要编】',
  '- 音标、词性、英英释义拿不准时留空字符串，不要猜一个看起来像的。',
  '- 拿不准的义项、例句、注释宁可不给，也不要凑数。',
  '- 输入乱码、无法识别、或不是任何自然语言时：kind 用 "sentence"，translation 填 "无法识别输入内容"，key_points 给空数组。',
  '',
  '语言方向：输入以中文为主译成英文，否则译成简体中文。',
  '所有字符串用纯文本，不要出现 **、*、# 等 markdown 标记。',
  '所有字段都必须出现；没有内容用空字符串或空数组，不要省略字段。'
].join('\n');

function errText(e) {
  return (e && e.message) ? e.message : String(e);
}

function say(title, subtitle, copy) {
  efto.output([{ title: title, subtitle: subtitle || '', copy: copy || '' }]);
}

// 模型偶尔会套一层 ```json 或前后带说明，这里只截取第一个完整 JSON 对象。
function parseModelJson(text) {
  var s = String(text || '').trim();
  s = s.replace(/^```(?:json)?\s*/i, '').replace(/\s*```$/, '');
  var start = s.indexOf('{');
  var end = s.lastIndexOf('}');
  if (start < 0 || end <= start) return null;
  try {
    return JSON.parse(s.slice(start, end + 1));
  } catch (e) {
    return null;
  }
}

function cleanList(v, max) {
  if (!Array.isArray(v)) return [];
  var out = [];
  for (var i = 0; i < v.length && out.length < max; i++) {
    var s = typeof v[i] === 'string' ? v[i].trim() : '';
    if (s) out.push(s);
  }
  return out;
}

// 只判定"明显是句子"的输入：有句读标点、换行，或英文 3 个词以上。
// 宁可放过（give up 这类短语不能被误判成句子），命中时也只是让模型重答一次。
function looksLikeSentence(text) {
  if (/[。！？!?；;，,\n]/.test(text)) return true;
  var words = text.match(/[A-Za-z][A-Za-z'’-]*/g) || [];
  return words.length >= 3;
}

// 词典卡片：每行一个可复制的信息块，和列表渲染的 title/subtitle 对齐。
function wordRows(d) {
  var rows = [];
  var headword = String(d.headword || '').trim();
  var pos = String(d.part_of_speech || '').trim();
  var head = [headword, pos].filter(Boolean).join(' · ');
  var phon = [];
  var uk = String(d.phonetic_uk || '').trim();
  var us = String(d.phonetic_us || '').trim();
  if (uk) phon.push('英 ' + uk);
  if (us) phon.push('美 ' + us);
  if (head) rows.push({ title: head, subtitle: phon.join('   ') || '词典', copy: headword || head });

  var defEn = String(d.definition_en || '').trim();
  if (defEn) rows.push({ title: defEn, subtitle: '英文释义', copy: defEn });

  var zh = cleanList(d.meanings_zh, 4);
  if (zh.length) {
    rows.push({ title: zh.join('；'), subtitle: '中文释义', copy: zh.join('；') });
  }

  var examples = Array.isArray(d.examples) ? d.examples : [];
  var n = 0;
  for (var i = 0; i < examples.length && n < 3; i++) {
    var ex = examples[i] || {};
    var en = String(ex.en || '').trim();
    if (!en) continue;
    n++;
    rows.push({ title: en, subtitle: String(ex.zh || '').trim(), copy: en });
  }
  return rows;
}

function sentenceRows(d, text) {
  var rows = [];
  var tr = String(d.translation || '').trim();
  if (tr) rows.push({ title: tr, subtitle: '译文 · 单击复制', copy: tr });
  rows.push({ title: text, subtitle: '原文', copy: text });
  cleanList(d.key_points, 3).forEach(function (p) {
    rows.push({ title: p, subtitle: '注释', copy: p });
  });
  return rows;
}

function ask(text, forceSentence) {
  var user = forceSentence
    ? text + '\n\n（程序判定：以上是句子或问候语，只能返回 B 型 kind="sentence"。）'
    : text;
  return efto.ai.chat({
    messages: [
      { role: 'system', content: SYSTEM_PROMPT },
      { role: 'user', content: user }
    ],
    temperature: 0
  });
}

function emit(res, text) {
  var raw = String((res && res.content) || '').trim();
  var data = parseModelJson(raw);
  var rows = null;
  if (data && data.kind === 'word') rows = wordRows(data);
  else if (data && data.kind === 'sentence') rows = sentenceRows(data, text);

  if (rows && rows.length) {
    efto.output(rows);
    return;
  }
  if (raw) {
    // 模型没按约定返回 JSON：原样展示，避免把结果吞掉。
    console.warn('翻译结果不是预期 JSON，按原文展示');
    efto.output([
      { title: raw, subtitle: '模型原始输出 · 单击复制', copy: raw },
      { title: text, subtitle: '原文', copy: text }
    ]);
    return;
  }
  console.error('翻译失败：模型返回空内容');
  say('翻译失败', '模型返回空内容，请检查 设置 → 模型', text);
}

efto.onPluginEnter(function (action) {
  var text = action && typeof action.payload === 'string' ? action.payload.trim() : '';
  if (!text) {
    say('请输入要翻译的文本', '例如：fy hello world，或 翻译 你好世界');
    return;
  }

  say('正在翻译…', '调用默认模型', text);

  ask(text).then(function (res) {
    var data = parseModelJson(String((res && res.content) || ''));
    // 输入明显是句子，模型却给了词条（如「你好世界」→ Hello, World · phrase）：
    // 带着明确指令重问一次，第二次仍不合规就按原样展示，不做无限重试。
    if (data && data.kind === 'word' && looksLikeSentence(text)) {
      return ask(text, true).then(function (retry) {
        emit(retry, text);
      });
    }
    emit(res, text);
  }).catch(function (e) {
    var msg = errText(e);
    // 同时进日志：CLI（cli plugin-run）能拿到 [plugin-log:error]，不依赖列表行
    console.error('翻译失败：' + msg);
    say('翻译失败', msg, text);
  });
});
