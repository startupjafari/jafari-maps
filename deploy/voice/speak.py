"""Озвучка для Jafari Maps: небольшой сервер вокруг Piper (отдельная программа, GPL-3.0-or-later).

python3 -I speak.py --root /папка/voice --port 8692
GET  /health -> {"languages": ["en", "kk", "ru"]}
POST /speak  {"text": "...", "lang": "ru"} -> WAV, 16 бит, моно

Слушает только этот компьютер. Текст не пишется ни в журнал, ни на диск.
"""

import argparse
import io
import json
import sys
import threading
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MAX_BODY = 8192
MAX_TEXT = 1000


def load(root: Path, threads: int, speaker: int) -> dict:
    sys.path.insert(0, str(root / "speak"))
    import onnxruntime
    from piper_tts import PiperVoice, SynthesisConfig
    from piper_tts.config import PiperConfig

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = threads
    options.inter_op_num_threads = 1
    # Ждущие потоки не должны занимать процессор.
    options.add_session_config_entry("session.intra_op.allow_spinning", "0")
    voices = {}
    for model in sorted((root / "voices").glob("*.onnx")):
        lang = model.name[:2]
        if lang in voices:
            continue
        config = PiperConfig.from_dict(json.loads(Path(f"{model}.json").read_text("utf-8")))
        session = onnxruntime.InferenceSession(str(model), options, providers=["CPUExecutionProvider"])
        who = SynthesisConfig(speaker_id=min(speaker, config.num_speakers - 1) if config.num_speakers > 1 else None)
        voices[lang] = (PiperVoice(session=session, config=config, download_dir=root), who)
    return voices


def wav(voice, how, text: str) -> bytes:
    out = io.BytesIO()
    with wave.open(out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(voice.config.sample_rate)
        for i, part in enumerate(voice.synthesize(text, how)):
            if i:
                w.writeframes(bytes(2 * int(voice.config.sample_rate * 0.25)))
            w.writeframes(part.audio_int16_bytes)
    return out.getvalue()


class Handler(BaseHTTPRequestHandler):
    server_version = "jafari-voice"
    sys_version = ""
    protocol_version = "HTTP/1.1"
    timeout = 20
    voices: dict = {}
    busy = threading.Lock()

    def log_message(self, *_):
        pass

    def answer(self, status: int, kind: str, body: bytes):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def refuse(self, status: int, code: str):
        self.close_connection = True
        self.answer(status, "application/json", json.dumps({"error": code}).encode())

    def do_GET(self):
        if self.path != "/health":
            return self.refuse(404, "not_found")
        self.answer(200, "application/json", json.dumps({"languages": sorted(self.voices)}).encode())

    def do_POST(self):
        if self.path != "/speak":
            return self.refuse(404, "not_found")
        size = self.headers.get("Content-Length", "")
        if not size.isdigit() or int(size) > MAX_BODY:
            return self.refuse(413, "too_large")
        try:
            asked = json.loads(self.rfile.read(int(size)))
            text, lang = asked["text"], asked["lang"]
            voice, how = self.voices[lang]
            # Двойные скобки у Piper — запись звуков, а не текст.
            text = text.replace("[", " ").replace("]", " ").strip()
            if not 0 < len(text) <= MAX_TEXT:
                raise ValueError
        except (ValueError, KeyError, TypeError, AttributeError):
            return self.refuse(400, "bad_request")
        try:
            with self.busy:
                sound = wav(voice, how, text)
        except Exception as e:  # noqa: BLE001 — в журнал идёт только вид ошибки, без текста
            print(f"озвучка не удалась: {type(e).__name__}", file=sys.stderr, flush=True)
            return self.refuse(500, "failed")
        self.answer(200, "audio/wav", sound)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, required=True)
    p.add_argument("--port", type=int, default=8692)
    p.add_argument("--threads", type=int, default=4)
    p.add_argument("--speaker", type=int, default=0, help="голос в модели с несколькими голосами")
    a = p.parse_args()
    Handler.voices = load(a.root, a.threads, a.speaker)
    server = ThreadingHTTPServer(("127.0.0.1", a.port), Handler)
    print(f"Озвучка: http://127.0.0.1:{a.port}, языки: {', '.join(sorted(Handler.voices))}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
