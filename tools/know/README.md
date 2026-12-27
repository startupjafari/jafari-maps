# База знаний Jafari Nano

Файл `<данные>/know/know.sqlite`: факты Wikidata (CC0) и статьи Википедии (CC BY-SA 4.0). Сервер открывает его при запуске; без него Nano отвечает только по данным карты.

1. Рабочий каталог — пустой, не в репозитории. `python3 items.py` — темы, `python3 facts.py` — факты, `python3 join.py` — `know.jsonl`. Запросы идут к QLever, повтор после сбоя продолжает с места.
2. Статьи — файлы ZIM из https://download.kiwix.org/zim/wikipedia/ ; сверить sha256. `nopic` — полные тексты, `mini` — только вступления.
3. `jmaps --data ДАННЫЕ know --facts know.jsonl --articles ru=ПОЛНЫЙ.zim --articles ru=ОБЩИЙ.zim --articles kk=… --articles en=…` — самые полные первыми. Около 4 минут и 416 МБ на 184 838 статей.
4. Перезапустить сервер.
