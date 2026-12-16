// ocr/ocr-python.js —— 离线 OCR 的 Python 推理实现（与 ocr-node.js 同一算法）。
//
// 由 efto.python.run 以 `python -c <SOURCE> <jobJson>` 执行。
// Python 侧 sys.path[0] 不是 cwd，因此源码开头显式把 <cwd>/vendor 插到搜索路径最前面。
// 出参：stdout 一行 ASCII JSON（json.dumps ensure_ascii=True）。

'use strict';

// 注意：源码字符串里的 Python import 行不能以 "import " 开头——插件的 detect_esm
// 是逐行词法扫描，会把它误判成 ESM 语法；用模板插值把首词拆开，产出仍是原样 Python。
var source = `
${'import'} sys, os, json, hashlib, time

sys.path.insert(0, os.path.abspath('vendor'))

def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=True, separators=(',', ':')) + chr(10))
    sys.stdout.flush()
    sys.exit(0)

def fail(code, message):
    emit({'ok': False, 'code': code, 'error': str(message)})

try:
    job = json.loads(sys.argv[1] if len(sys.argv) > 1 else '')
except Exception as e:
    fail('BAD_JOB', '参数不是合法 JSON: ' + str(e))
if not isinstance(job, dict):
    fail('BAD_JOB', '缺少任务参数')

if job.get('op') == 'save':
    try:
        out_path = str(job.get('outPath') or '')
        parent = os.path.dirname(out_path)
        if parent:
            os.makedirs(parent, exist_ok=True)
        with open(out_path, 'w', encoding='utf-8') as f:
            f.write(str(job.get('text') or ''))
        emit({'ok': True, 'path': out_path})
    except Exception as e:
        fail('SAVE_FAILED', '写文件失败: ' + str(e))

if job.get('op') not in ('warmup', 'ocr'):
    fail('BAD_JOB', '不支持的操作: ' + str(job.get('op')))

STARTED = time.time()

MODELS = [
    {'file': 'PP-OCRv6_det_small.onnx', 'sha256': '090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f'},
    {'file': 'PP-OCRv6_rec_small.onnx', 'sha256': '6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884'},
    {'file': 'ppocrv6_dict.txt', 'sha256': 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d'},
    {'file': 'ch_ppocr_mobile_v2.0_cls_mobile.onnx', 'sha256': 'e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c'},
]

def find_models_dir():
    if job.get('modelsDir'):
        return os.path.abspath(str(job['modelsDir']))
    cwd = os.getcwd()
    packaged = os.path.join(cwd, 'models')
    if os.path.isdir(packaged):
        return packaged
    dev = os.path.abspath(os.path.join(cwd, '..', '..', 'tools', 'ocr-models'))
    if os.path.isdir(dev):
        return dev
    return ''

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()

def verify_models(d):
    if not d:
        fail('MODEL_MISSING', '离线模型不可用：找不到模型目录（插件缺少 models/）')
    for m in MODELS:
        p = os.path.join(d, m['file'])
        if not os.path.isfile(p):
            fail('MODEL_MISSING', '离线模型不可用：缺少 ' + m['file'])
    for m in MODELS:
        p = os.path.join(d, m['file'])
        try:
            digest = sha256_file(p)
        except Exception as e:
            fail('MODEL_MISSING', '离线模型不可用：无法读取 ' + m['file'] + '（' + str(e) + '）')
        if digest != m['sha256']:
            fail('MODEL_HASH_MISMATCH', '离线模型不可用：' + m['file'] + ' 哈希不符（文件可能损坏，请重装 OCR 插件）')
    return d

MODELS_DIR = verify_models(find_models_dir())

try:
    ${'import'} numpy as np
    ${'import'} onnxruntime as ort
    from PIL import Image
except Exception as e:
    fail('DEP_MISSING', '离线引擎缺少依赖模块：' + str(e) + '（请重装或更新 OCR 插件）')

Image.MAX_IMAGE_PIXELS = None

DET_MODEL = os.path.join(MODELS_DIR, 'PP-OCRv6_det_small.onnx')
REC_MODEL = os.path.join(MODELS_DIR, 'PP-OCRv6_rec_small.onnx')
CLS_MODEL = os.path.join(MODELS_DIR, 'ch_ppocr_mobile_v2.0_cls_mobile.onnx')
DICT_FILE = os.path.join(MODELS_DIR, 'ppocrv6_dict.txt')

DET_MEAN = [0.485, 0.456, 0.406]
DET_STD = [0.229, 0.224, 0.225]
HALF_MEAN = [0.5, 0.5, 0.5]
HALF_STD = [0.5, 0.5, 0.5]

def create_sessions():
    opts = ort.SessionOptions()
    return {
        'det': ort.InferenceSession(DET_MODEL, sess_options=opts, providers=['CPUExecutionProvider']),
        'cls': ort.InferenceSession(CLS_MODEL, sess_options=opts, providers=['CPUExecutionProvider']),
        'rec': ort.InferenceSession(REC_MODEL, sess_options=opts, providers=['CPUExecutionProvider']),
    }

def planar_from_rgb(rgb, dst_w, dst_h, canvas_w, mean, std):
    im = Image.fromarray(rgb).resize((dst_w, dst_h), Image.BILINEAR)
    arr = np.asarray(im, dtype=np.float32) / 255.0
    bgr = arr[:, :, ::-1].transpose(2, 0, 1)
    m = np.array(mean, dtype=np.float32).reshape(3, 1, 1)
    s = np.array(std, dtype=np.float32).reshape(3, 1, 1)
    norm = (bgr - m) / s
    if canvas_w != dst_w:
        out = np.zeros((3, dst_h, canvas_w), dtype=np.float32)
        out[:, :, :dst_w] = norm
        return out
    return norm

def det_postprocess(pred, out_w, out_h, det_w, det_h, work_w, work_h):
    thresh = 0.3
    box_thresh = 0.45
    unclip_ratio = 1.5
    sx = det_w / float(out_w)
    sy = det_h / float(out_h)
    dx = work_w / float(det_w)
    dy = work_h / float(det_h)
    mask = pred > thresh
    mask_bytes = mask.astype(np.uint8).tobytes()
    visited = bytearray(out_w * out_h)
    ys, xs = np.nonzero(mask)
    boxes = []
    for k in range(len(ys)):
        if len(boxes) >= 1000:
            break
        x = int(xs[k])
        y = int(ys[k])
        start = y * out_w + x
        if visited[start]:
            continue
        visited[start] = 1
        stack = [start]
        min_x = max_x = x
        min_y = max_y = y
        while stack:
            p = stack.pop()
            py = p // out_w
            px = p - py * out_w
            if px < min_x: min_x = px
            if px > max_x: max_x = px
            if py < min_y: min_y = py
            if py > max_y: max_y = py
            for oy in (-1, 0, 1):
                ny = py + oy
                if ny < 0 or ny >= out_h:
                    continue
                base = ny * out_w
                for ox in (-1, 0, 1):
                    if ox == 0 and oy == 0:
                        continue
                    nx = px + ox
                    if nx < 0 or nx >= out_w:
                        continue
                    ni = base + nx
                    if not visited[ni] and mask_bytes[ni]:
                        visited[ni] = 1
                        stack.append(ni)
        score = float(pred[min_y:max_y + 1, min_x:max_x + 1].mean())
        if score < box_thresh:
            continue
        x0 = min_x * sx
        y0 = min_y * sy
        x1 = (max_x + 1) * sx
        y1 = (max_y + 1) * sy
        bw = x1 - x0
        bh = y1 - y0
        if bw < 3 or bh < 3:
            continue
        expand = (bw * bh) * unclip_ratio / (2 * (bw + bh))
        x0 -= expand
        y0 -= expand
        x1 += expand
        y1 += expand
        wx0 = max(0.0, x0 * dx)
        wy0 = max(0.0, y0 * dy)
        wx1 = min(float(work_w), x1 * dx)
        wy1 = min(float(work_h), y1 * dy)
        if wx1 - wx0 < 2 or wy1 - wy0 < 2:
            continue
        boxes.append((wx0, wy0, wx1 - wx0, wy1 - wy0))
    boxes.sort(key=lambda b: (b[1] + b[3] / 2.0, b[0]))
    return boxes

def crop_rgb(arr, box):
    h_img, w_img = arr.shape[0], arr.shape[1]
    x0 = max(0, int(box[0]))
    y0 = max(0, int(box[1]))
    x1 = min(w_img, int(box[0] + box[2] + 0.999999))
    y1 = min(h_img, int(box[1] + box[3] + 0.999999))
    if x1 - x0 < 1 or y1 - y0 < 1:
        return None
    return np.ascontiguousarray(arr[y0:y1, x0:x1, :])

def cls_score(sessions, crop):
    data = planar_from_rgb(crop, 192, 48, 192, HALF_MEAN, HALF_STD)
    inp = sessions['cls'].get_inputs()[0].name
    out = sessions['cls'].run(None, {inp: data[None, :, :, :]})[0]
    if out is None or out.shape[-1] < 2:
        return 0.0
    return float(out[0, 1])

def ctc_decode(probs, chars):
    idx = probs.argmax(axis=1)
    vals = probs.max(axis=1)
    prev = -1
    parts = []
    kept = []
    for t in range(idx.shape[0]):
        best = int(idx[t])
        if best != 0 and best != prev:
            if best < len(chars):
                parts.append(chars[best])
            kept.append(float(vals[t]))
        prev = best
    score = sum(kept) / len(kept) if kept else 0.0
    return ''.join(parts), score

def rec_text(sessions, crop, chars):
    h, w = crop.shape[0], crop.shape[1]
    ratio = w / float(max(1, h))
    resized_w = max(1, int(np.ceil(48 * ratio)))
    img_w = max(320, resized_w)
    img_w = int(np.ceil(img_w / 8.0)) * 8
    data = planar_from_rgb(crop, resized_w, 48, img_w, HALF_MEAN, HALF_STD)
    inp = sessions['rec'].get_inputs()[0].name
    out = sessions['rec'].run(None, {inp: data[None, :, :, :]})[0]
    probs = out[0]
    return ctc_decode(probs, chars)

def load_chars():
    with open(DICT_FILE, 'r', encoding='utf-8') as f:
        raw = f.read().replace('\\r', '')
    lines = raw.split('\\n')
    while lines and lines[-1] == '':
        lines.pop()
    return ['blank'] + lines + [' ']

def recognize():
    image_path = job.get('imagePath') if isinstance(job.get('imagePath'), str) else ''
    if not image_path:
        fail('BAD_JOB', '缺少图片路径')
    if not os.path.isfile(image_path):
        fail('IMAGE_READ', '读取图片失败：找不到文件 ' + image_path)
    try:
        im = Image.open(image_path).convert('RGB')
    except Exception as e:
        fail('IMAGE_DECODE', '图片解码失败：' + str(e))
    orig_w, orig_h = im.size
    max_side = max(orig_w, orig_h)
    down_scale = 1.0
    if max_side > 8000:
        scale = 4096.0 / max_side
        nw = max(1, int(round(orig_w * scale)))
        nh = max(1, int(round(orig_h * scale)))
        im = im.resize((nw, nh), Image.BILINEAR)
        down_scale = nw / float(orig_w)
    arr = np.asarray(im, dtype=np.uint8)
    work_h, work_w = arr.shape[0], arr.shape[1]

    chars = load_chars()
    sessions = create_sessions()
    det_ratio = 1.0
    if max(work_w, work_h) > 960:
        det_ratio = 960.0 / float(max(work_w, work_h))
    det_w = max(32, int(round(work_w * det_ratio / 32.0) * 32))
    det_h = max(32, int(round(work_h * det_ratio / 32.0) * 32))
    det_in = planar_from_rgb(arr, det_w, det_h, det_w, DET_MEAN, DET_STD)
    det_name = sessions['det'].get_inputs()[0].name
    det_out = sessions['det'].run(None, {det_name: det_in[None, :, :, :]})[0]
    pred = np.asarray(det_out[0, 0], dtype=np.float32)
    out_h, out_w = pred.shape[0], pred.shape[1]
    boxes = det_postprocess(pred, out_w, out_h, det_w, det_h, work_w, work_h)

    items = []
    for box in boxes:
        crop = crop_rgb(arr, box)
        if crop is None:
            continue
        if cls_score(sessions, crop) > 0.9:
            crop = np.ascontiguousarray(crop[::-1, ::-1])
        text, score = rec_text(sessions, crop, chars)
        text = text.strip()
        if not text:
            continue
        items.append({
            'box': {
                'x': int(round(box[0] / down_scale)),
                'y': int(round(box[1] / down_scale)),
                'w': int(round(box[2] / down_scale)),
                'h': int(round(box[3] / down_scale)),
            },
            'text': text,
            'score': round(float(score), 3),
        })
    emit({
        'ok': True,
        'runtime': 'python',
        'items': items,
        'image': {'width': orig_w, 'height': orig_h},
        'elapsedMs': int((time.time() - STARTED) * 1000),
    })

try:
    if job.get('op') == 'warmup':
        create_sessions()
        emit({'ok': True, 'runtime': 'python', 'warmupMs': int((time.time() - STARTED) * 1000)})
    recognize()
except SystemExit:
    raise
except Exception as e:
    fail('INTERNAL', '离线推理失败：' + str(e))
`;

exports.SOURCE = source;
