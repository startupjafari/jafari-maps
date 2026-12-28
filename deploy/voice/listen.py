"""Распознавание речи для Jafari Maps: небольшой сервер вокруг GigaAM Multilingual v2 (MIT) — казахский, русский, английский.

python3 -I listen.py --root /папка/voice --port 8691   (первый запуск готовит модель и пишет 1 ГБ в ~/.cache/jafari-voice)
GET  /health    -> {"status": "ok", "languages": ["en", "kk", "ru"], "sure": ["en", "kk", "ru"]}
POST /inference (multipart/form-data, file: WAV 16 кГц, 16 бит, моно) -> {"text": "Астанаға ұш."}

Запрос такой же, как у whisper-server из whisper.cpp: программы заменяют одна другую. Язык модель узнаёт сама.
Слушает только этот компьютер. Ни звук, ни слова не пишутся ни в журнал, ни на диск.
"""

import argparse
import errno
import hashlib
import io
import json
import os
import re
import shutil
import sys
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MAX_BODY = 2 << 20
RATE = 16_000
WINDOW, HOP, MELS = 320, 160, 64
LANGS = ["en", "kk", "ru"]
SHORT = 8
np = None


def endings_kk(stem: str) -> list[str]:
    """Падежи казахского имени по последнему звуку; гармония — обе: у чужих названий она бывает разной."""
    end = stem[-1]
    out = []
    for a, y, g, q in (("а", "ы", "ғ", "қ"), ("е", "і", "г", "к")):
        if re.search(r"(?:с|з|л|н|т|р|ң|қал)[ыі]$", stem) and " " in stem:
            # «Каспий теңізі», «Балқаш көлі»: принадлежность.
            out += [f"н{a}", f"нд{a}", f"н{a}н", "н", f"н{y}ң", f"нд{a}{g}{y}"]
        elif end in "аәеиоөуұүыіэюяё" and end not in "у":
            out += [f"{g}{a}", f"д{a}", f"д{a}н", f"н{y}", f"н{y}ң", f"д{a}{g}{y}"]
        elif end in "мнң":
            out += [f"{g}{a}", f"д{a}", f"н{a}н", f"д{y}", f"н{y}ң", f"д{a}{g}{y}"]
        elif end in "йлруьжз":
            out += [f"{g}{a}", f"д{a}", f"д{a}н", f"д{y}", f"д{y}ң", f"д{a}{g}{y}"]
        else:
            out += [f"{q}{a}", f"т{a}", f"т{a}н", f"т{y}", f"т{y}ң", f"т{a}{g}{y}"]
    return out


RU = [
    ("ия", ("ии", "ию", "ией")),
    ("ый", ("ого", "ому", "ом")),
    ("ий", ("ия", "ию", "ием", "ии")),
    ("а", ("ы", "и", "е", "у", "ой")),
    ("я", ("и", "е", "ю", "ей")),
    ("ы", ("", "ов", "ам", "ами", "ах")),
    ("ь", ("и", "я", "ю", "ью", "ем", "е")),
    ("й", ("я", "ю", "ем", "е")),
]


def forms(name: str, lang: str) -> list[str]:
    low = name.lower()
    if lang == "kk":
        return [name, *(name + e for e in endings_kk(low))]
    if lang == "ru":
        # «Новой Зеландии»: первое слово склоняется тоже.
        first, _, last = name.partition(" ")
        if last and re.search("(?:ая|ый|ий|ой|ое)$", first):
            return [name, *(f"{first[:-2]}{e} {x}" for x in forms(last, lang) for e in ("ая", "ой", "ую", "ое", "ого", "ому", "ом", "ий", "им", "ем", "ые", "ых"))]
        for end, others in RU:
            if low.endswith(end):
                return [name, *(name[: -len(end)] + e for e in others)]
        if low[-1] in "бвгджзклмнпрстфхцчшщ":
            return [name, *(name + e for e in ("а", "у", "ом", "е"))]
    return [name]


def plain(s: str) -> str:
    return re.sub(r"[^\w ]", "", re.sub(r"[-‐–—]", " ", s.lower().replace("ё", "е"))).strip()


class Words:
    """Слова карты и названия мест: чего ждать в просьбе и как это пишется."""

    def __init__(self, root: Path):
        self.common: set[str] = set()
        # Как названия пишутся: «нью йоркті» -> «Нью-Йоркті».
        self.names: dict[str, str] = {}
        for line in (root / "map-words.txt").read_text("utf-8").splitlines():
            if not line.startswith("#"):
                self.common.update(plain(w) for w in line.split())
        for line in (root / "names.tsv").read_text("utf-8").splitlines():
            for lang, name in zip(("kk", "ru", "en"), line.split("\t"), strict=True):
                for f in forms(name, lang):
                    p = plain(f)
                    if len(p) > 2 and p not in self.common:
                        self.names.setdefault(p, f)
        self.longest = max(n.count(" ") for n in self.names) + 1
        self.known = {w for n in self.names for w in n.split()} | self.common
        self.by_length: dict[int, tuple] = {}
        for n in range(3, 24):
            # Названия из двух слов — тоже: «қан тәңірі», «хантәңірі».
            words = sorted(w for w in {w for w in self.names if w.count(" ") < 2} if len(w) == n)
            if words:
                self.by_length[n] = (words, np.array([[ord(c) for c in w] for w in words], np.int32))

    def near(self, word: str) -> str | None:
        """Название, которое отличается на одну букву, длинное — на две; `None`: такого нет или их несколько."""
        most = 1 if len(word) < 9 else 2
        found: list[tuple[int, str]] = []
        for n in range(len(word) - most, len(word) + most + 1):
            if n not in self.by_length:
                continue
            words, codes = self.by_length[n]
            row = np.repeat(np.arange(len(word) + 1, dtype=np.int32)[:, None], len(words), 1)
            for j in range(n):
                before, row = row, np.empty_like(row)
                row[0] = j + 1
                for i, c in enumerate(word, 1):
                    row[i] = np.minimum(np.minimum(before[i] + 1, row[i - 1] + 1), before[i - 1] + (codes[:, j] != ord(c)))
            found += [(int(row[-1, k]), words[k]) for k in np.flatnonzero(row[-1] <= most)]
        if not found:
            return None
        least = min(d for d, _ in found)
        best = [w for d, w in found if d == least]
        shortest = min(best, key=len)
        # Две разные догадки — не догадка; формы одного слова — одна.
        return shortest if all(w.startswith(shortest[:4]) for w in best) else None

    def mended(self, text: str) -> str:
        """Названия — как их пишут, просьба — как её набрали бы на клавиатуре."""
        # Слова и то, что между ними.
        parts = re.split(r"([\w']+)", text.strip().removesuffix("."))
        words = [plain(w) for w in parts[1::2]]
        for i, w in enumerate(words):
            after = words[i + 1] if i + 1 < len(words) else ""
            # «Жанар таулар» — одно слово.
            if len(w) > 3 and w + after in self.common and parts[2 * i + 2] == " ":
                parts[2 * i + 1 : 2 * i + 4] = [parts[2 * i + 1] + after]
                words[i : i + 2] = [w + after]
                continue
            pair = f"{w} {after}"
            if after and parts[2 * i + 2] == " " and len(pair) > 7 and pair not in self.names and not {w, after} <= self.known:
                better = self.near(pair)
                if better and " " in better:
                    words[i : i + 2] = better.split()
                    parts[2 * i + 1], parts[2 * i + 3] = words[i : i + 2]
                    continue
            # Похожее на название поправляется, только если и модель сочла его названием: прочие слова она слышит лучше списка.
            if len(w) > 4 and w not in self.known and (i or len(words) < 3) and parts[2 * i + 1][0].isupper():
                words[i] = self.near(w) or w
                if words[i] != w:
                    parts[2 * i + 1 : 2 * i + 2] = [words[i]]
        # «Астанаға ұш»: в конце просьбы «три» не говорят, а звучит почти так же.
        if 1 < len(words) <= SHORT and words[-1] in ("үш", "ыш", "уш"):
            words[-1] = parts[-2] = "ұш"
        i = 0
        while i < len(words):
            for n in range(min(self.longest, len(words) - i), 0, -1):
                between = parts[2 * i + 2 : 2 * (i + n) - 1 : 2]
                name = self.names.get(" ".join(words[i : i + n]))
                if name and all(b in (" ", "-") for b in between):
                    parts[2 * i + 1 : 2 * (i + n)] = [name] + [""] * (2 * n - 2)
                    i += n
                    break
            else:
                # Большая буква в начале — от предложения, а не от названия. Казахские просьбы с названия чаще и начинаются.
                if i == 0 and len(words) > 1 and parts[1][1:].islower() and (words[0] in self.common or not re.search("[әғқңөұүһі]", text)):
                    parts[1] = parts[1].lower()
                i += 1
        return "".join(parts).strip()


def filters():
    """Треугольные фильтры по шкале мел (HTK), как при обучении модели."""
    mel = lambda f: 2595 * np.log10(1 + f / 700)  # noqa: E731
    points = 700 * (10 ** (np.linspace(0, mel(RATE / 2), MELS + 2) / 2595) - 1)
    slopes = points[None] - np.linspace(0, RATE / 2, WINDOW // 2 + 1)[:, None]
    width = np.diff(points)
    return np.maximum(0, np.minimum(-slopes[:, :-2] / width[:-1], slopes[:, 2:] / width[1:])).astype(np.float32)


def copy(of: Path, to: Path):
    # Малыми частями: диск Windows не отдаёт больших, когда памяти мало.
    with of.open("rb") as a, to.open("wb") as b:
        shutil.copyfileobj(a, b, 1 << 16)


class Ear:
    def __init__(self, root: Path, threads: int, cache: Path):
        import onnxruntime

        onnxruntime.set_default_logger_severity(3)
        level = onnxruntime.GraphOptimizationLevel

        def session(model: Path, made: Path | None = None):
            options = onnxruntime.SessionOptions()
            options.intra_op_num_threads = threads
            options.inter_op_num_threads = 1
            # Ждущие потоки не должны занимать процессор, а память — оставаться занятой после длинной записи.
            options.add_session_config_entry("session.intra_op.allow_spinning", "0")
            options.enable_cpu_mem_arena = False
            if made:
                options.graph_optimization_level = level.ORT_ENABLE_EXTENDED
                options.optimized_model_filepath = str(made)
                options.add_session_config_entry("session.optimized_model_external_initializers_file_name", f"{made.name}.data")
                options.add_session_config_entry("session.optimized_model_external_initializers_min_size_in_bytes", "1024")
                options.add_session_config_entry("session.save_external_prepacked_constant_initializers", "1")
            elif model.name == "encoder.onnx":
                options.graph_optimization_level = level.ORT_DISABLE_ALL
            return onnxruntime.InferenceSession(str(model), options, providers=["CPUExecutionProvider"])

        models = root / "models"
        source = models / "gigaam-encoder.int4.onnx"
        # Веса, разложенные под этот процессор, система читает прямо из файла: занятой памяти втрое меньше,
        # запуск вдвое быстрее. Для другого процессора или другой версии раскладка другая. Лежат на своём диске Linux:
        # с диска Windows (/mnt/…) большие файлы читаются медленно, а при занятой памяти не читаются вовсе.
        flags = re.search(r"^flags.*$", Path("/proc/cpuinfo").read_text(), re.M)
        about = source.stat()
        kind = f"{onnxruntime.__version__} {about.st_size} {about.st_mtime_ns} {flags and flags[0]}"
        ready = cache / f"ready-{hashlib.sha256(kind.encode()).hexdigest()[:12]}"
        if not ready.exists():
            print("Готовлю модель для этого процессора, это один раз", flush=True)
            began = time.monotonic()
            for old in cache.glob("ready-*"):
                shutil.rmtree(old)
            part = cache / f"ready-{os.getpid()}.part"
            part.mkdir(parents=True)
            copy(source, part / "source.onnx")
            copy(models / "gigaam-decoder.onnx", part / "decoder.onnx")
            session(part / "source.onnx", part / "encoder.onnx")
            (part / "source.onnx").unlink()
            part.rename(ready)
            print(f"Модель готова за {time.monotonic() - began:.0f} с", flush=True)
            # Подготовка оставляет за собой гигабайт занятой памяти: начинаем заново. Номер и имя процесса те же: по имени его находит run-voice.sh.
            os.execv(sys.executable, ["python3", "-I", *sys.argv])
        self.encoder = session(ready / "encoder.onnx")
        self.decoder = session(ready / "decoder.onnx")
        lines = (models / "gigaam-vocab.txt").read_text("utf-8").split("\n")
        self.pieces = [line.rsplit(" ", 1)[0] for line in lines if line]
        self.window = np.hanning(WINDOW + 1)[:-1].astype(np.float32)
        self.filters = filters()
        self.words = Words(root / "words")

    def said(self, samples) -> str:
        frames = np.lib.stride_tricks.sliding_window_view(samples, WINDOW)[::HOP]
        spectrum = np.fft.rfft(frames * self.window, n=WINDOW)
        power = spectrum.real**2 + spectrum.imag**2
        mel = np.log(np.clip(power @ self.filters, 1e-9, 1e9)).T[None].astype(np.float32)
        size = np.array([mel.shape[-1]], np.int64)
        # Первое место — «узнай язык сама». Подсказка почти не помогает своему языку, а чужому мешает:
        # при казахском интерфейсе говорят и по-русски.
        language = np.zeros((1, 32), np.float32)
        language[0, 0] = 1
        names = [i.name for i in self.encoder.get_inputs()]
        lengths, projected = self.encoder.run(None, dict(zip(names, (mel, size, language), strict=True)))
        # Первая голова пишет с большими буквами, знаками и числами.
        tokens = self.decoder.run(None, {"projected": projected, "lengths": lengths})[0][:, 0, 0]
        return "".join(self.pieces[t] for t in tokens.tolist() if t >= 0).replace("▁", " ").strip()

    def hear(self, samples) -> str:
        return self.words.mended(self.said(samples))


def sound_of(body: bytes, kind: str):
    """Поле file из multipart/form-data как числа от -1 до 1."""
    edge = re.search(r'boundary="?([\w.\-]{1,100})"?', kind)
    if not edge:
        raise ValueError
    for part in body.split(b"--" + edge[1].encode())[1:]:
        head, _, data = part.partition(b"\r\n\r\n")
        if re.search(rb'name="file"', head):
            with wave.open(io.BytesIO(data.removesuffix(b"\r\n"))) as w:
                if (w.getframerate(), w.getnchannels(), w.getsampwidth()) != (RATE, 1, 2):
                    raise ValueError
                samples = np.frombuffer(w.readframes(31 * RATE), "<i2").astype(np.float32) / 32768
            if len(samples) < RATE // 10:
                raise ValueError
            return samples
    raise ValueError


class Handler(BaseHTTPRequestHandler):
    server_version = "jafari-voice"
    sys_version = ""
    protocol_version = "HTTP/1.1"
    timeout = 20
    ear: Ear
    busy = threading.Lock()

    def log_message(self, *_):
        pass

    def answer(self, status: int, body: dict):
        data = json.dumps(body, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refuse(self, status: int, code: str):
        self.close_connection = True
        self.answer(status, {"error": code})

    def do_GET(self):
        if self.path != "/health":
            return self.refuse(404, "not_found")
        self.answer(200, {"status": "ok", "languages": LANGS, "sure": LANGS})

    def do_POST(self):
        if self.path != "/inference":
            return self.refuse(404, "not_found")
        size = self.headers.get("Content-Length", "")
        if not size.isdigit() or int(size) > MAX_BODY:
            return self.refuse(413, "too_large")
        try:
            samples = sound_of(self.rfile.read(int(size)), self.headers.get("Content-Type", ""))
        except (ValueError, EOFError, RuntimeError, wave.Error):  # RuntimeError — wave о неверной длине частей
            return self.refuse(400, "bad_request")
        try:
            with self.busy:
                text = self.ear.hear(samples)
        except Exception as e:  # noqa: BLE001 — в журнал идёт только вид ошибки, без слов
            print(f"распознавание не удалось: {type(e).__name__}", file=sys.stderr, flush=True)
            return self.refuse(500, "failed")
        self.answer(200, {"text": text})


def load(root: Path, threads: int, cache: Path) -> Ear:
    global np
    sys.path.insert(0, str(root / "speak"))
    import numpy

    np = numpy
    return Ear(root, threads, cache)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, required=True)
    p.add_argument("--port", type=int, default=8691)
    p.add_argument("--threads", type=int, default=6)
    home = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    p.add_argument("--cache", type=Path, default=home / "jafari-voice", help="1 ГБ: модель, подготовленная для этого процессора")
    a = p.parse_args()
    Handler.ear = load(a.root, a.threads, a.cache)
    # Первый запрос не должен ждать подготовки модели.
    Handler.ear.hear(np.zeros(RATE, np.float32))
    # После замены программы порт ещё до минуты держат соединения прежней.
    for left in reversed(range(90)):
        try:
            server = ThreadingHTTPServer(("127.0.0.1", a.port), Handler)
            break
        except OSError as e:
            if e.errno != errno.EADDRINUSE or not left:
                raise
            time.sleep(1)
    print(f"Распознавание: http://127.0.0.1:{a.port}, языки: {', '.join(LANGS)}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
