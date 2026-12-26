# Голос Jafari Nano: что скачивается, откуда и на каких условиях

Проверено 26.12.2026. Всё можно использовать в коммерческой работе. Контрольные суммы сверяет `get-voice.sh`.

## Программы

| Что | Версия | Источник | Лицензия | sha256 |
|---|---|---|---|---|
| whisper.cpp (`listen/whisper-server`) | 1.9.6 | github.com/ggml-org/whisper.cpp, собирается из исходного кода | MIT | `7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445` (архив кода) |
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
| Распознавание `ggml-small-q5_1.bin` (многоязычная) | huggingface.co/ggerganov/whisper.cpp, `5359861c`; исходная модель — OpenAI Whisper small | MIT | `ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb` |
| Русский голос `ru_RU-denis-medium` | huggingface.co/rhasspy/piper-voices, `6992629d` | записи CC0 (OHF-Voice/voice-datasets), основа — голос rdh, CC0 | `879bc365cb14d1380e3f5ed6044162ccf54c99f6161871569b7f830aec3ce841` |
| Казахский голос `kk_KZ-issai-high` (6 дикторов) | там же | записи CC BY 4.0: KazakhTTS2, ISSAI, Назарбаев Университет (github.com/IS2AI/Kazakh_TTS); обучен с нуля | `4dee767c893e8535da821447d12cb030e3569e11254c14030a1da5d8b2222c16` |
| Казахский голос `kk_KZ-raya-x_low`, запасной, лёгкий | там же | записи CC BY 4.0: KazakhTTS, ISSAI; обучен с нуля | `75552af00254baee9f85b976877e039f9530ea86ddb83d70262b72925785a0aa` |
| Английский голос `en_US-ljspeech-medium` | там же | записи LJ Speech — общественное достояние; обучен с нуля | `6f52a751e2349abe7a76735eb09dc1875298c77ea2342ffd2fef79ff81b87f22` |

**CC BY 4.0** требует указать автора: «Казахский голос: KazakhTTS2, ISSAI, Назарбаев Университет, CC BY 4.0».

Сборник голосов piper-voices помечен как MIT, но лицензия у каждого голоса своя (`MODEL_CARD` лежит рядом с моделью).

## Не взяты

- `ru_RU-ruslan` и `en_US-hfc_female` — записи CC BY-NC-SA: коммерческое использование запрещено.
- `ru_RU-irina` — лицензия записей неизвестна.
- `en_US-libritts_r` — дообучен от голоса lessac, записи которого даны только для исследований.
