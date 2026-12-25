#!/bin/bash
# Uses the app as a doctor would (realuse.swift) and prints what happened.
#   run.sh "path/to/Aesplin Dictation.app" folder paste_method scenario...
set -u
app=$1; folder=$2; method=$3; shift 3
here=$(cd "$(dirname "$0")" && pwd)
id=com.aesplin.dictation
settings="$HOME/Library/Application Support/$id"
logs="$HOME/Library/Logs/$id"
mkdir -p "$folder/speech" "$folder/shots" "$folder/firefox" "$settings/models"
folder=$(cd "$folder" && pwd)
cp -R "$here/pages" "$here/media.js" "$folder/"
: > "$folder/results.txt"

allow() { # database service client
  local db="/Library/Application Support/com.apple.TCC/TCC.db"; [ "$1" = user ] && db="$HOME$db"
  sudo sqlite3 "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('$2','$3',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "allowed $2 for $3"
}
allow system kTCCServiceAccessibility $id
allow user kTCCServiceMicrophone $id || { sudo find / -name 'TCC*.db' -not -path '/System/Volumes/*' 2>/dev/null; allow system kTCCServiceMicrophone $id; }
for s in kTCCServiceAccessibility kTCCServiceScreenCapture; do allow system $s com.aesplin.realuse; done

# --- The virtual microphone, and what is said into it ---------------------------
if [ ! -e /Library/Audio/Plug-Ins/HAL/BlackHole2ch.driver ]; then
  HOMEBREW_NO_AUTO_UPDATE=1 brew install --cask blackhole-2ch >/tmp/brew.txt 2>&1 || tail -5 /tmp/brew.txt
  HOMEBREW_NO_AUTO_UPDATE=1 brew install switchaudio-osx >>/tmp/brew.txt 2>&1 || tail -5 /tmp/brew.txt
  sudo killall -9 coreaudiod; sleep 4
fi
for way in input output system; do SwitchAudioSource -t $way -s 'BlackHole 2ch'; done
speak() { # name words
  [ -e "$folder/speech/$1.wav" ] && return
  say -v Samantha -r 165 -o "$folder/speech/$1.aiff" "$2" && afconvert -f WAVE -d LEI16@44100 -c 1 "$folder/speech/$1.aiff" "$folder/speech/$1.wav"
}
speak pain 'chest pain at rest period'
speak note 'Impression colon no acute ischemic changes period next line the patient was started on apixaban five milligrams twice daily period'
speak letter 'Dear colleague comma thank you for seeing this patient period'

# --- The models ------------------------------------------------------------------------
model() { [ -s "$settings/models/$2" ] || curl -sSfL -o "$settings/models/$2" "https://huggingface.co/handy-computer/$1/resolve/main/$2"; ls -l "$settings/models/$2"; }
model medasr-gguf medasr-Q8_0.gguf
case " $* " in *' everyday '*) model cohere-transcribe-2.0-nano-gguf cohere-transcribe-2.0-nano-Q8_0.gguf;; esac

# --- The hands ---------------------------------------------------------------------------
hands=/tmp/RealUse.app
if [ ! -e "$hands" ]; then
  mkdir -p "$hands/Contents/MacOS"
  swiftc -O "$here/realuse.swift" -o "$hands/Contents/MacOS/realuse" || exit 1
  cat > "$hands/Contents/Info.plist" <<'X'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.aesplin.realuse</string><key>CFBundleExecutable</key><string>realuse</string><key>CFBundleName</key><string>RealUse</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>
X
  codesign --force -s - "$hands"
fi
for browser in 'Google Chrome' Firefox 'Microsoft Edge'; do sudo xattr -dr com.apple.quarantine "/Applications/$browser.app" 2>/dev/null; done
cat > "$folder/firefox/user.js" <<'X'
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
X

# --- The app ---------------------------------------------------------------------------------
python3 - "$here/settings_store.json" "$settings/settings_store.json" "$method" <<'X'
import json, sys
s = json.load(open(sys.argv[1])); s["settings"]["paste_method"] = sys.argv[3]
json.dump(s, open(sys.argv[2], "w"))
X
rm -f "$logs"/*
open -n --stdout "$folder/app-out.txt" --stderr "$folder/app-err.txt" "$app" --args --start-hidden
for i in $(seq 1 40); do grep -q 'aesplin\|handy' "$logs"/*.log 2>/dev/null && break; sleep 0.5; done
sleep 6
open -n -W --stdout "$folder/out.txt" --stderr "$folder/err.txt" "$hands" --args "$folder" "$@" &
opened=$!
for i in $(seq 1 600); do kill -0 $opened 2>/dev/null || break; sleep 1; done
kill -0 $opened 2>/dev/null && { echo 'the hands never finished'; pkill -f RealUse.app; }
echo "===== RESULTS, $method ====="; cat "$folder/results.txt"; tail -20 "$folder/err.txt" | cut -c1-300
echo '===== LOG ====='; tail -c 40000 "$logs"/*.log | grep -v TRACE | cut -c1-240 | tail -150
for f in "$HOME/Library/Logs/DiagnosticReports"/*; do case "$f" in *esplin*|*ealuse*) echo "===== CRASH $f"; head -c 5000 "$f";; esac; done
pkill -x aesplin; sleep 2
grep -q '^SUMMARY' "$folder/results.txt" && ! grep -q '^FAIL' "$folder/results.txt"
