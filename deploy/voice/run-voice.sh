#!/bin/bash
# Голос Jafari Nano: распознавание (listen.py, 8691) и озвучка (Piper, 8692), только на этом компьютере.
# bash run-voice.sh — запустить, bash run-voice.sh stop — остановить. Папка с программами: VOICE=/путь
# EAR=whisper — слушать прежней программой, whisper-server (по-казахски она часто ошибается).
here=$(cd "$(dirname "$0")" && pwd)
V=${VOICE:-$here}
listen=${JMAPS_VOICE_LISTEN_PORT:-8691} speak=${JMAPS_VOICE_SPEAK_PORT:-8692}
# Больше шести потоков не ускоряют, а мешают остальным
threads=${VOICE_THREADS:-6}
pid() { pgrep -f "^$1" | head -1; }
whisper="$V/listen/whisper-server .*--port $listen( |$)" ear="python3 -I $here/listen.py .*--port $listen( |$)" mouth="python3 -I $here/speak.py .*--port $speak( |$)"
stop() { for p in "$@"; do kill "$p" && while kill -0 "$p" 2>/dev/null; do sleep .2; done; done; }
if [ "$1" = stop ]; then
  # shellcheck disable=SC2046
  stop $(pid "$ear") $(pid "$whisper") $(pid "$mouth")
  echo "Голос остановлен"; exit
fi
if [ "$EAR" = whisper ]; then
  [ -x "$V/listen/whisper-server" ] || { echo "Нет whisper-server в $V: WHISPER=1 bash $here/get-voice.sh $V"; exit 1; }
  # shellcheck disable=SC2046
  stop $(pid "$ear")
  mkdir -p "$V/listen/empty"
  if [ -z "$(pid "$whisper")" ]; then
    OMP_WAIT_POLICY=passive GOMP_SPINCOUNT=2000 setsid nohup "$V/listen/whisper-server" -m "$V/models/ggml-small-q5_1.bin" -t "$threads" -bo 1 -bs 1 -nt -sns --public "$V/listen/empty" --host 127.0.0.1 --port "$listen" > "$V/listen.log" 2>&1 < /dev/null &
  fi
  ear=$whisper
else
  [ -s "$V/models/gigaam-encoder.int4.onnx" ] || { echo "Нет модели распознавания в $V: bash $here/get-voice.sh $V"; exit 1; }
  # Порт один: прежняя программа уступает его новой.
  # shellcheck disable=SC2046
  stop $(pid "$whisper")
  if [ -z "$(pid "$ear")" ]; then
    setsid nohup python3 -I "$here/listen.py" --root "$V" --threads "$threads" --port "$listen" > "$V/listen.log" 2>&1 < /dev/null &
  fi
fi
if [ -z "$(pid "$mouth")" ]; then
  setsid nohup python3 -I "$here/speak.py" --root "$V" --threads 4 --port "$speak" > "$V/speak.log" 2>&1 < /dev/null &
fi
# Первый запуск готовит модель: обычно до полуминуты, на занятом компьютере — несколько минут.
for _ in {1..1200}; do
  curl -sf -m 2 -o /dev/null "http://127.0.0.1:$listen/health" && curl -sf -m 2 -o /dev/null "http://127.0.0.1:$speak/health" && { echo "Готово: слушает $listen (pid $(pid "$ear")), говорит $speak (pid $(pid "$mouth"))"; exit; }
  sleep .5
  [ -n "$(pid "$ear")" ] && [ -n "$(pid "$mouth")" ] || break
done
echo "Голос не ответил, смотрите $V/listen.log и $V/speak.log"; exit 1
