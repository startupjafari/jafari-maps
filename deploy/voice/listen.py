"""Распознавание речи для Jafari Maps: небольшой сервер вокруг GigaAM Multilingual (MIT) — казахский, русский, английский.

python3 -I listen.py --root /папка/voice --port 8691
GET  /health    -> {"status": "ok", "languages": ["en", "kk", "ru"], "sure": ["en", "kk", "ru"]}
POST /inference (multipart/form-data, поле file: WAV 16 кГц, 16 бит, моно) -> {"text": "Астанаға ұш"}

Запрос такой же, как у whisper-server из whisper.cpp: программы заменяют одна другую. Язык модель узнаёт сама.
Слушает только этот компьютер. Ни звук, ни слова не пишутся ни в журнал, ни на диск.
"""

import argparse
import io
import json
import re
import sys
import threading
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MAX_BODY = 2 << 20
RATE = 16_000
WINDOW, HOP, MELS = 320, 160, 64
LANGS = ["en", "kk", "ru"]
# Во сколько раз (в логарифме) слово из словаря может звучать хуже услышанного и всё же быть взято вместо него.
# В короткой фразе, а просьбы к карте коротки, слова карты ждут скорее, чем в длинной речи.
MARGIN, SHORT_MARGIN, SHORT = 3.0, 6.0, 8
np = None


def endings_kk(stem: str) -> list[str]:
    """Падежи казахского имени по гармонии гласных и последнему звуку."""
    vowels = [c for c in stem if c in "аәеиоөуұүыіэюяё"]
    if not vowels:
        return []
    kinds = {"аоұыяёю": "a", "әеөүіэ": "e"}
    last = next((k for v, k in kinds.items() if vowels[-1] in v), "ae")
    end = stem[-1]
    out = []
    for k in last:
        a, y = ("а", "ы") if k == "a" else ("е", "і")
        g, q = ("ғ", "қ") if k == "a" else ("г", "к")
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
        single = {w for n in self.names for w in n.split()} | self.common
        # «Хантәңірі»: два слова названия, сказанные слитно.
        self.parted = {n.replace(" ", ""): n for n in self.names if n.count(" ") == 1 and len(n) > 7}
        single |= self.parted.keys()
        self.known = single
        self.by_length: dict[int, tuple] = {}
        for n in range(3, 24):
            words = sorted(w for w in single if len(w) == n)
            if words:
                self.by_length[n] = (words, np.array([[ord(c) for c in w] for w in words], np.int32))

    def near(self, word: str) -> list[str]:
        """Слова словаря, которые отличаются на одну букву, длинные — на две."""
        most = 1 if len(word) < 7 else 2
        found = []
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
            found += [words[k] for k in np.flatnonzero(row[-1] <= most)]
        return found

    def written(self, words: list[str]) -> str:
        out, i = [], 0
        while i < len(words):
            for n in range(min(self.longest, len(words) - i), 0, -1):
                name = self.names.get(" ".join(words[i : i + n]))
                if name:
                    out.append(name)
                    i += n
                    break
            else:
                out.append(words[i])
                i += 1
        text = " ".join(out)
        return text[:1].upper() + text[1:]


def filters():
    """Треугольные фильтры по шкале мел (HTK), как при обучении модели."""
    mel = lambda f: 2595 * np.log10(1 + f / 700)  # noqa: E731
    points = 700 * (10 ** (np.linspace(0, mel(RATE / 2), MELS + 2) / 2595) - 1)
    slopes = points[None] - np.linspace(0, RATE / 2, WINDOW // 2 + 1)[:, None]
    width = np.diff(points)
    return np.maximum(0, np.minimum(-slopes[:, :-2] / width[:-1], slopes[:, 2:] / width[1:])).astype(np.float32)


class Ear:
    def __init__(self, root: Path, threads: int):
        import onnxruntime

        options = onnxruntime.SessionOptions()
        options.intra_op_num_threads = threads
        options.inter_op_num_threads = 1
        # Ждущие потоки не должны занимать процессор, а память — оставаться занятой после длинной записи.
        options.add_session_config_entry("session.intra_op.allow_spinning", "0")
        options.enable_cpu_mem_arena = False
        self.session = onnxruntime.InferenceSession(str(root / "models/multilingual_ctc.int8.onnx"), options, providers=["CPUExecutionProvider"])
        lines = (root / "models/multilingual_vocab.txt").read_text("utf-8").splitlines()
        self.letters = [line.rsplit(" ", 1)[0].replace("▁", " ") for line in lines if line]
        self.code = {c: i for i, c in enumerate(self.letters)}
        self.blank = len(self.letters) - 1
        self.space = self.code[" "]
        self.window = np.hanning(WINDOW + 1)[:-1].astype(np.float32)
        self.filters = filters()
        self.words = Words(root / "words")

    def sounds(self, samples):
        """Логарифмы вероятностей букв по кадрам в 40 мс."""
        frames = np.lib.stride_tricks.sliding_window_view(samples, WINDOW)[::HOP]
        spectrum = np.fft.rfft(frames * self.window, n=WINDOW)
        power = spectrum.real**2 + spectrum.imag**2
        mel = np.log(np.clip(power @ self.filters, 1e-9, 1e9)).T[None].astype(np.float32)
        size = np.array([mel.shape[-1]], np.int64)
        return self.session.run(["log_probs"], {"features": mel, "feature_lengths": size})[0][0]

    def fits(self, probs, word: str) -> float:
        """Насколько вероятно, что в этих кадрах сказано это слово (CTC)."""
        codes = [self.blank]
        for c in word:
            if c not in self.code:
                return -np.inf
            codes += [self.code[c], self.blank]
        codes = np.array(codes)
        if len(probs) < len(word):
            return -np.inf
        skip = np.zeros(len(codes), bool)
        skip[3::2] = codes[3::2] != codes[1:-2:2]
        own = probs[:, codes]
        path = np.full(len(codes), -np.inf, np.float64)
        path[:2] = own[0, :2]
        for row in own[1:]:
            best = np.logaddexp(path, np.concatenate(([-np.inf], path[:-1])))
            best[skip] = np.logaddexp(best, np.concatenate(([-np.inf, -np.inf], path[:-2])))[skip]
            path = best + row
        return float(np.logaddexp(path[-1], path[-2]))

    def hear(self, samples) -> str:
        probs = self.sounds(samples)
        best = probs.argmax(-1)
        # Слово и его кадры: от пробела до пробела.
        parts, word, start, last = [], "", 0, self.blank
        for t, c in enumerate([*best.tolist(), self.space]):
            if c == self.space and (last != self.space or t == len(best)):
                if word:
                    parts.append((word, start, t))
                word, start = "", t + 1
            elif c not in (self.blank, self.space) and c != last:
                word += self.letters[c]
            elif c == self.space:
                start = t + 1
            last = c
        margin = SHORT_MARGIN if len(parts) <= SHORT else MARGIN
        words = [self.mended(w, probs[a:b], margin) for w, a, b in parts]
        # «Астанаға ұш»: в конце просьбы «три» не говорят, а звучит почти так же.
        if len(words) > 1 and words[-1] in ("үш", "ыш", "уш"):
            words[-1] = "ұш"
        return self.words.written(" ".join(self.words.parted.get(w, w) for w in words).split())

    def mended(self, word: str, probs, margin: float) -> str:
        if len(word) < 3 or word in self.words.known:
            return word
        near = self.words.near(word)
        if not near:
            return word
        fit, better = max((self.fits(probs, w), w) for w in near)
        return better if fit > self.fits(probs, word) - margin else word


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
        except (ValueError, EOFError, wave.Error):
            return self.refuse(400, "bad_request")
        try:
            with self.busy:
                text = self.ear.hear(samples)
        except Exception as e:  # noqa: BLE001 — в журнал идёт только вид ошибки, без слов
            print(f"распознавание не удалось: {type(e).__name__}", file=sys.stderr, flush=True)
            return self.refuse(500, "failed")
        self.answer(200, {"text": text})


def load(root: Path, threads: int) -> Ear:
    global np
    sys.path.insert(0, str(root / "speak"))
    import numpy

    np = numpy
    return Ear(root, threads)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, required=True)
    p.add_argument("--port", type=int, default=8691)
    p.add_argument("--threads", type=int, default=6)
    a = p.parse_args()
    Handler.ear = load(a.root, a.threads)
    # Первый запрос не должен ждать подготовки модели.
    Handler.ear.hear(np.zeros(RATE, np.float32))
    server = ThreadingHTTPServer(("127.0.0.1", a.port), Handler)
    print(f"Распознавание: http://127.0.0.1:{a.port}, языки: {', '.join(LANGS)}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
