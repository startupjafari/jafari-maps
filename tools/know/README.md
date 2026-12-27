# База знаний Jafari Nano

Файл `<данные>/know/know.sqlite`: факты Wikidata (CC0) и статьи Википедии (CC BY-SA 4.0). Сервер открывает его при запуске; без него Nano отвечает только по данным карты.

1. Рабочий каталог — пустой, не в репозитории. `python3 items.py` — темы, `python3 facts.py` — факты, `python3 join.py` — `know.jsonl`. Запросы идут к QLever, повтор после сбоя продолжает с места.
2. Статьи — файлы ZIM из https://download.kiwix.org/zim/wikipedia/ ; сверить sha256. `nopic` — полные тексты, `mini` — только вступления. Для русского нужен `wikipedia_ru_top_nopic` (1,3 ГБ): без него на вопросы о странах и вещах в статьях нет ответа.
3. `jmaps --data ДАННЫЕ know --facts know.jsonl --articles ru=ПОЛНЫЙ.zim --articles ru=ОБЩИЙ.zim --articles kk=… --articles en=…` — самые полные первыми. Около 8 минут и 1,2 ГБ на 185 039 статей; рядом не запускать ничего тяжёлого: нужно до 3 ГБ памяти.
4. Перезапустить сервер.
