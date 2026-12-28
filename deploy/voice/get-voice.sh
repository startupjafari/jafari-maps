#!/bin/bash
# Скачивает и собирает голос Jafari Nano в указанную папку: распознавание (GigaAM Multilingual v2) и озвучку (Piper).
# bash get-voice.sh /папка — нужны curl, python3 3.12 с pip; в систему ничего не ставится.
# WHISPER=1 — ещё и прежнее распознавание, whisper.cpp (нужен g++), см. run-voice.sh, EAR=whisper.
# Версии и контрольные суммы закреплены; лицензии — в LICENSES.md рядом.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
to=${1:?Папка, например /srv/jafari-maps/voice}
mkdir -p "$to"/{models,voices,speak}
to=$(cd "$to" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

# get <файл> <sha256 или -> <адрес>
get() {
  if [[ ! -s $1 ]]; then curl -fsSL -A jafari-maps/1.0 --retry 3 -o "$1.part" "$3"; mv "$1.part" "$1"; fi
  [[ $2 = - ]] || echo "$2  $1" | sha256sum -c --quiet || { rm -f "$1"; echo "Файл повреждён или подменён: $1" >&2; exit 1; }
}

# Распознавание: казахский, русский, английский одной моделью
at=https://huggingface.co/ai-babai/gigaam-multilingual-v2-onnx/resolve/a9885c32af82df8fc72f0659c9bab5599e566290
get "$to/models/gigaam-encoder.int4.onnx" 6d6bac76de138ec8af2c76652ddabc9b41c9c515f298a3bf236c54a27e75192a $at/int4/multilingual_v2_rnnt_encoder.int4.onnx
get "$to/models/gigaam-decoder.onnx" 7cba5f1245f9c14d2b9ec70c33d49b83babd864bb6753e8b6031dd4d7f1e80cc $at/multilingual_v2_rnnt_advance.onnx
get "$to/models/gigaam-LICENSE" d02ed0afc408cb4ed5eb34b233096ad8c3db8b6751cd9385276a6725dbf92925 $at/LICENSE
get "$to/models/gigaam-LICENSE-APACHE-2.0" cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 $at/LICENSE-APACHE-2.0
get "$to/models/gigaam-NOTICE" 3c8a3a8477970a4306a9af076b85fd2f0064a3bb59466a3fe7f9114fbba7f412 $at/NOTICE
get "$to/models/gigaam-vocab.txt" 0d6873073f5ba056dcd2ecd57654f27ff84c2474c7b399b6d39a9dfecdf533f1 https://huggingface.co/istupakov/gigaam-multilingual-v2-onnx/resolve/39b9977f675ece233cb98c6a6aad03262bc47165/multilingual_v2_rnnt_e2e_vocab.txt

whisper=1.9.6
if [[ -n ${WHISPER:-} && ! -x $to/listen/whisper-server ]]; then
  mkdir -p "$to/listen"
  echo "Собираю whisper.cpp $whisper…"
  get "$work/whisper.tgz" 7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445 https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$whisper
  tar xzf "$work/whisper.tgz" -C "$work"
  cd "$work/whisper.cpp-$whisper"
  mkdir -p "$work/gen" "$work/o"
  printf '#pragma once\n#define GGML_VERSION "whisper-%s"\n#define GGML_COMMIT "release"\n' $whisper > "$work/gen/ggml-version.h"
  # Процессоры с AVX2 (с 2013 года); на других: MARCH=x86-64-v2 bash get-voice.sh …
  # OpenMP: потоки, которые ждут остальных, спят, а не занимают процессор (run-voice.sh, OMP_WAIT_POLICY)
  flags="-O3 -fopenmp -DGGML_USE_OPENMP -DNDEBUG -march=${MARCH:-x86-64-v3} -pthread -D_GNU_SOURCE -D_XOPEN_SOURCE=600 -DGGML_SCHED_MAX_COPIES=4 -DGGML_USE_CPU -DGGML_USE_CPU_REPACK -DWHISPER_VERSION=\"$whisper\" -I$work/gen -Iinclude -Iggml/include -Iggml/src -Iggml/src/ggml-cpu -Isrc -w"
  find ggml/src -maxdepth 1 \( -name '*.c' -o -name '*.cpp' \) > "$work/list"
  find ggml/src/ggml-cpu -maxdepth 1 \( -name '*.c' -o -name '*.cpp' \) >> "$work/list"
  ls ggml/src/ggml-cpu/{amx,tiled}/*.cpp ggml/src/ggml-cpu/arch/x86/{quants.c,repack.cpp} src/whisper.cpp src/aneforge/whisper-aneforge.cpp examples/{common,common-whisper,server/server}.cpp >> "$work/list"
  # shellcheck disable=SC2016
  FLAGS=$flags OUT=$work/o xargs -P "${JOBS:-4}" -I{} sh -c 'f={}; o=$OUT/$(echo $f | tr / _).o; case $f in examples/*) FLAGS="-Iexamples $FLAGS";; esac; case $f in *.c) gcc -std=c11 $FLAGS -c $f -o $o;; *) g++ -std=c++17 $FLAGS -c $f -o $o;; esac' < "$work/list"
  g++ -pthread -static-libstdc++ -static-libgcc "$work"/o/*.o -Wl,-Bstatic -lgomp -Wl,-Bdynamic -ldl -o "$to/listen/whisper-server"
  cp LICENSE "$to/listen/LICENSE"
  cd /
fi
[[ -z ${WHISPER:-} ]] || get "$to/models/ggml-small-q5_1.bin" ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin

if [[ ! -d $to/speak/piper_tts ]]; then
  echo "Скачиваю Piper…"
  PIP_NO_INPUT=1 PIP_DISABLE_PIP_VERSION_CHECK=1 python3 -I -m pip install -q --target "$to/speak" --no-deps --only-binary :all: --require-hashes -r "$here/speak.txt"
fi
get "$to/speak/piper1-gpl-1.9.2.tar.gz" c79ebd6e00cbe68bb7e9df5154bc800b18445751ddc5af1719094aea064eb15c https://codeload.github.com/OHF-Voice/piper1-gpl/tar.gz/refs/tags/v1.9.2
get "$to/speak/espeak-ng-724808c5.tar.gz" 7d8ebd78201923a443245362a928999977d1721c3eeba596eafc6ea8db7e243c https://codeload.github.com/espeak-ng/espeak-ng/tar.gz/724808c5a83f9ef95fdd0db886ba7ba537ff224a

# voice <каталог в репозитории> <имя> <sha256 модели> <sha256 описания>
voice() {
  local at=https://huggingface.co/rhasspy/piper-voices/resolve/6992629d6fdfcf57cbf19cae34e747a532a390f6/$1
  get "$to/voices/$2.onnx" "$3" "$at/$2.onnx"
  get "$to/voices/$2.onnx.json" "$4" "$at/$2.onnx.json"
  get "$to/voices/$2.MODEL_CARD" - "$at/MODEL_CARD"
}
voice ru/ru_RU/denis/medium ru_RU-denis-medium 879bc365cb14d1380e3f5ed6044162ccf54c99f6161871569b7f830aec3ce841 5891b94580ae739a8cdc5d17591db6800333f85164d13599aca893883d99b9eb
voice kk/kk_KZ/issai/high kk_KZ-issai-high 4dee767c893e8535da821447d12cb030e3569e11254c14030a1da5d8b2222c16 eb145ac8712b87beda9f0266e95b98cad76acce89d4626cd8b1408234e9842f0
voice kk/kk_KZ/raya/x_low kk_KZ-raya-x_low 75552af00254baee9f85b976877e039f9530ea86ddb83d70262b72925785a0aa b8a239282afd4094e19a1aab0d44623e3bc4c7b4150d57c39ce972193c9e70e3
voice en/en_US/ljspeech/medium en_US-ljspeech-medium 6f52a751e2349abe7a76735eb09dc1875298c77ea2342ffd2fef79ff81b87f22 141d612cc0a95ed7efc1ca936b845c2364967f2e9217c5dbfcf69fc4d6c65860
[[ $here = "$to" ]] || cp -r "$here"/{LICENSES.md,listen.py,speak.py,run-voice.sh,words} "$to/"
echo "Готово. Запуск: bash $to/run-voice.sh"
