#!/bin/bash
# TEMPORARY, never merged. Runs on a real Mac what GitHub's Macs can't: SpeechTranscriber,
# the recogniser that Microphonia uses unless told otherwise. It works in this folder only,
# never opens the microphone, and prints numbers. Apple's English speech model is the one
# thing it may add to the Mac, as Microphonia itself would.
set -euo pipefail
cd "$(dirname "$0")/.."; mkdir -p out
first=${FIRST:-speech}   # GitHub's Macs, which can't run "speech", try this script with FIRST=dictation
only=${ONLY:-99999}      # how many recordings of each set
[ "$(uname -m)" = arm64 ] && [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 26 ] || { echo "This needs an Apple silicon Mac with macOS 26 or newer."; exit 1; }
xcrun --find swiftc >/dev/null 2>&1 || { echo "There is no Swift compiler here. Nothing was installed."; exit 1; }
echo "$(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(($(sysctl -n hw.memsize) / 1073741824)) GB, $(xcrun swiftc --version 2>&1 | head -1)"
here="$PWD"
if [ ! -x out/run ]; then
  [ -d microphonia ] || git clone --quiet https://github.com/mustafa-boorenie/microphonia-app microphonia
  (cd microphonia && git checkout --quiet 0de55ba && xcrun swiftc -suppress-warnings -swift-version 5 -target arm64-apple-macosx26.0 -O -DAPPLE_CLEANUP Core/*.swift Shared/Audio.swift "$here/speech/run.swift" -o "$here/out/run")
fi
python3 -m venv env && env/bin/pip -q install rapidfuzz "whisper-normalizer==0.1.12" "num2words==0.5.6" 2>&1 | grep -i error || true
mkdir -p real results
python3 speech/fetch.py corti real/corti; python3 speech/fetch.py eka real/eka
c=speech/clips
one() { [ -s "results/$3.json" ] || out/run "$1" "$2" "results/$3.json" "${@:4:$only}"; }
for s in hard nn_clean nn_clinic brand_clean brand_clinic notes; do one $first - "speech.$s" $c/$s/*; done
one $first - speech.corti real/corti/*
one $first - speech.eka real/eka/*
for s in hard brand_clean brand_clinic; do one $first speech/words.txt "speech.$s.words" $c/$s/*; done
one dictation - dictation.hard $c/hard/*
one dictation - dictation.corti real/corti/*
echo "== numbers"; env/bin/python -W ignore speech/score.py results real
