"""Проверка listen.py без модели: VOICE=/папка/voice python3 deploy/voice/listen_test.py (оттуда берётся только NumPy)."""

import io
import os
import sys
import unittest
import wave
from pathlib import Path

here = Path(__file__).parent
sys.path[:0] = [str(here), str(Path(os.environ["VOICE"]) / "speak")]
import listen  # noqa: E402
import numpy  # noqa: E402

listen.np = numpy
WORDS = listen.Words(here / "words")


class Heard(unittest.TestCase):
    def test_names_are_written_as_names(self):
        for heard, want in {
            "Астанаға ұш.": "Астанаға ұш",
            "Талдықорғанға үш.": "Талдықорғанға ұш",
            "Қан тәңірі шыңы.": "Хан Тәңірі шыңы",
            "Нью йоркті көрсет.": "Нью-Йоркті көрсет",
            "Индонезия жанар таулары.": "Индонезия жанартаулары",
            "Покажи Мадагаскаф!": "покажи Мадагаскар!",
            "лети в усть каменогорск": "лети в Усть-Каменогорск",
            "Столица Новой Зеландии — это где?": "столица Новой Зеландии — это где?",
            "What about new york?": "what about New York?",
            "": "",
            " . ": "",
        }.items():
            self.assertEqual(WORDS.mended(heard), want)

    def test_other_words_and_places_stay(self):
        for same in ("Ақсуат", "Қытайдың халқы қанша?", "аспан неге көк?", "расскажи про Малиновку", "Рим, Афина, Каирді көрсет", "сәлем, қалайсың?"):
            self.assertEqual(WORDS.mended(same)[1:], same[1:])

    def test_only_the_right_sound_is_taken(self):
        def form(rate: int, n: int) -> bytes:
            out = io.BytesIO()
            with wave.open(out, "wb") as w:
                w.setparams((1, 2, rate, 0, "NONE", ""))
                w.writeframes(b"\x01\x02" * n)
            return b'--x\r\ncontent-disposition: form-data; name="file"; filename="a.wav"\r\n\r\n' + out.getvalue() + b"\r\n--x--\r\n"

        kind = "multipart/form-data; boundary=x"
        self.assertEqual(len(listen.sound_of(form(16000, 8000), kind)), 8000)
        for body, k in ((form(8000, 8000), kind), (form(16000, 10), kind), (b"--x\r\n\r\n", kind), (form(16000, 8000), "text/plain")):
            with self.assertRaises((ValueError, EOFError, wave.Error)):
                listen.sound_of(body, k)


if __name__ == "__main__":
    unittest.main()
