# Голос Jafari Nano: что скачивается, откуда и на каких условиях

Проверено 26.12.2026. Всё можно использовать в коммерческой работе. Контрольные суммы сверяет `get-voice.sh`.

## Программы

| Что | Версия | Источник | Лицензия | sha256 |
|---|---|---|---|---|
| whisper.cpp (`listen/whisper-server`), запасное распознавание, только с `WHISPER=1` | 1.9.6 | github.com/ggml-org/whisper.cpp, собирается из исходного кода | MIT | `7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445` (архив кода) |
| Piper (`speak/piper_tts`), внутри espeak-ng | 1.9.2 | github.com/OHF-Voice/piper1-gpl, пакет PyPI `piper-tts` | **GPL-3.0-or-later** | `d6a62533362dc536efba5a71723a53c12676466904bea0ffe0d9e731b2e212a5` |
| исходный код Piper | 1.9.2 | там же | GPL-3.0-or-later | `c79ebd6e00cbe68bb7e9df5154bc800b18445751ddc5af1719094aea064eb15c` |
| ONNX Runtime | 1.32.0 | PyPI `onnxruntime` | MIT | `99e1074c4b2197accd5073052a465361be17b89c093b8ffb6e6bd8f986c52df8` |
| NumPy | 2.5.5 | PyPI `numpy` | BSD-3-Clause и совместимые | `704d819265e5d1064d932968e9ee85fff2103ccc78c05b878c06943ba27b8507` |

**GPL.** Piper и espeak-ng — отдельный процесс (`speak.py`), сервер карты обращается к нему по HTTP и с ним не собирается. `speak.py` в этом репозитории под Apache-2.0,
вместе с Piper он работает на условиях GPL-3.0. Кто передаёт папку с голосом другим, передаёт вместе с ней текст GPL (`speak/COPYING`) и исходный код: архив Piper лежит рядом
(`speak/piper1-gpl-1.9.2.tar.gz`), код espeak-ng
(`speak/espeak-ng-724808c5.tar.gz`, та версия, с которой собран Piper) — тоже.

## Модели

| Что | Источник и версия | Лицензия модели и записей | sha256 |
|---|---|---|---|
| Распознавание `gigaam-encoder.int4.onnx`, `gigaam-decoder.onnx`: казахский, русский, английский и ещё 18 языков | huggingface.co/ai-babai/gigaam-multilingual-v2-onnx, `a9885c32`; исходная модель — GigaAM Multilingual v2 (huggingface.co/ai-sage/GigaAM-Multilingual-v2, `c21483b5`, Сбер, 776 млн параметров) | MIT у исходных и у преобразованных весов; часть кода кодировщика — Apache-2.0 (Xiaomi, D. Povey, Z. Yao). Обучена на 155 000 ч речи; состав записей авторы подробно не раскрывают | `6d6bac76de138ec8af2c76652ddabc9b41c9c515f298a3bf236c54a27e75192a`, `7cba5f1245f9c14d2b9ec70c33d49b83babd864bb6753e8b6031dd4d7f1e80cc` |
| Словарь этой модели `gigaam-vocab.txt` | huggingface.co/istupakov/gigaam-multilingual-v2-onnx, `39b9977f` | MIT | `0d6873073f5ba056dcd2ecd57654f27ff84c2474c7b399b6d39a9dfecdf533f1` |
| Запасное распознавание `ggml-small-q5_1.bin` (многоязычная) | huggingface.co/ggerganov/whisper.cpp, `5359861c`; исходная модель — OpenAI Whisper small | MIT | `ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb` |
| Русский голос `ru_RU-denis-medium` | huggingface.co/rhasspy/piper-voices, `6992629d` | записи CC0 (OHF-Voice/voice-datasets), основа — голос rdh, CC0 | `879bc365cb14d1380e3f5ed6044162ccf54c99f6161871569b7f830aec3ce841` |
| Казахский голос `kk_KZ-issai-high` (6 дикторов) | там же | записи CC BY 4.0: KazakhTTS2, ISSAI, Назарбаев Университет (github.com/IS2AI/Kazakh_TTS); обучен с нуля | `4dee767c893e8535da821447d12cb030e3569e11254c14030a1da5d8b2222c16` |
| Казахский голос `kk_KZ-raya-x_low`, запасной, лёгкий | там же | записи CC BY 4.0: KazakhTTS, ISSAI; обучен с нуля | `75552af00254baee9f85b976877e039f9530ea86ddb83d70262b72925785a0aa` |
| Английский голос `en_US-ljspeech-medium` | там же | записи LJ Speech — общественное достояние; обучен с нуля | `6f52a751e2349abe7a76735eb09dc1875298c77ea2342ffd2fef79ff81b87f22` |

**MIT и Apache-2.0** требуют сохранить тексты лицензий: они лежат рядом с моделью (`models/gigaam-LICENSE`, `gigaam-LICENSE-APACHE-2.0`, `gigaam-NOTICE`).

`words/names.tsv` — названия мест на трёх языках из Wikidata, CC0; `words/map-words.txt` — свой список слов просьб.

**CC BY 4.0** требует указать автора: «Казахский голос: KazakhTTS2, ISSAI, Назарбаев Университет, CC BY 4.0».

Сборник голосов piper-voices помечен как MIT, но лицензия у каждого голоса своя (`MODEL_CARD` лежит рядом с моделью).

## Не взяты

- `ai-sage/GigaAM-Multilingual` первой версии (MIT) — вдвое быстрее и легче, но по-английски ошибается втрое чаще и не ставит больших букв и знаков.
- `shyngys879/kazakh-whisper-large-v3-turbo` и модели, сделанные из неё, `titan158/kazakh-russian-asr-gigaam`, `ai4kazakh/qwen3-asr-*`, Meta MMS — CC BY-NC: коммерческое использование запрещено.
  У переделок `d1nagul00/kazakh-whisper-turbo-ct2` указана Apache-2.0, но исходные веса — CC BY-NC, поэтому тоже нельзя.
- `KRASR/kazakh-russian-asr-*` — лицензия «other», условия неясны.

- `ru_RU-ruslan` и `en_US-hfc_female` — записи CC BY-NC-SA: коммерческое использование запрещено.
- `ru_RU-irina` — лицензия записей неизвестна.
- `en_US-libritts_r` — дообучен от голоса lessac, записи которого даны только для исследований.
