#!/bin/bash
# Uses the app as a doctor would (realuse.swift) and prints what happened.
#   run.sh "path/to/Aesplin Dictation.app" folder paste_method scenario...
# START=first: the app was never opened before, and typing isn't allowed yet. It
#   may use the microphone: macOS takes the answer to that from a person alone.
# START=notallowed: set up before, but the permission to type is gone.
# START=nomicrophone: set up before, and no microphone is plugged in.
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
  sudo sqlite3 -cmd ".timeout 4000" "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('$2','$3',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "allowed $2 for $3"
}
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
# The macOS 27 build machines have no graphics that WebKit can draw with, so every
# web view stays blank there, Safari's too, unless WebKit is told to draw without.
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 27 ] && defaults write -g WebKitDebugAcceleratedDrawingEnabled -bool false
# This machine is thrown away afterwards, so its settings may change without a password.
for right in system.preferences system.preferences.security; do sudo security authorizationdb write $right allow 2>&1 | grep -v '^YES'; done
case "${START:-}" in first|notallowed) tccutil reset Accessibility $id;; esac
[ "${START:-}" = notallowed ] && {
  # Allowed once, for a version before this one, as after an update.
  echo 'cdhash H"1111111111111111111111111111111111111111"' | csreq -r- -b /tmp/old.csreq
  sudo sqlite3 -cmd ".timeout 4000" "/Library/Application Support/com.apple.TCC/TCC.db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$id',0,2,4,1,X'$(xxd -p /tmp/old.csreq | tr -d '\n')',0,'UNUSED',0,$(date +%s));" && echo 'allowed for an older version'
}
case "${START:-}" in ''|nomicrophone) allow system kTCCServiceAccessibility $id;; esac
allow user kTCCServiceMicrophone $id || {
  # macOS 27 keeps the user's answers in one of these.
  sudo find /private/var/containers/Data/ProtectedSystem -name TCC.db 2>/dev/null | while read -r db; do
    sudo sqlite3 -cmd ".timeout 4000" "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceMicrophone','$id',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "allowed the microphone in $db"
  done
  sudo pkill -x tccd; pkill -x tccd; sleep 1
}
allow system kTCCServiceAccessibility com.aesplin.realuse

# --- The virtual microphone, and what is said into it ---------------------------
if [ "${START:-}" = nomicrophone ]; then
  echo "input devices: $(system_profiler SPAudioDataType 2>/dev/null | grep -B8 'Input Channels' | grep ':$' | tr -s ' ' | tr '\n' ' ')"
elif [ ! -e /Library/Audio/Plug-Ins/HAL/BlackHole2ch.driver ]; then
  HOMEBREW_NO_AUTO_UPDATE=1 brew install --cask blackhole-2ch >/tmp/brew.txt 2>&1 || tail -5 /tmp/brew.txt
  HOMEBREW_NO_AUTO_UPDATE=1 brew install switchaudio-osx >>/tmp/brew.txt 2>&1 || tail -5 /tmp/brew.txt
  sudo killall -9 coreaudiod; sleep 4
fi
[ "${START:-}" = nomicrophone ] || for way in input output system; do SwitchAudioSource -t $way -s 'BlackHole 2ch'; done
speak() { # name words
  [ -e "$folder/speech/$1.wav" ] && return
  say -v Samantha -r 165 -o "$folder/speech/$1.aiff" "$2" && afconvert -f WAVE -d LEI16@44100 -c 1 "$folder/speech/$1.aiff" "$folder/speech/$1.wav"
}
speak pain 'the chest pain is typical period'
speak note 'Impression colon no acute ischemic changes period next line the patient was started on apixaban five milligrams twice daily period'
speak letter 'Dear colleague [[slnc 400]] comma [[slnc 300]] thank you for seeing this patient [[slnc 600]] period'
# Pauses in which the microphone sends nothing at all, and a slash.
case " $* " in *' pause '*)
  speak slash 'I am going to prescribe Entresto twenty four slash twenty six milligrams twice daily period'
  speak pause1 'the heart rate is regular period [[slnc 3000]] continue apixaban five milligrams twice daily period'
  speak pause2 'she has no chest pain period [[slnc 3000]] echo in six months period'
  speak pause3 'the lungs are clear period [[slnc 3000]] I am going to prescribe Entresto twenty four slash twenty six milligrams twice daily period'
  speak pause4 'the patient feels well today [[slnc 3000]] metoprolol twenty five milligrams twice daily'
  speak pause5 'no edema comma [[slnc 3000]] no chest pain and slash or shortness of breath period'
  speak pause6 'echo shows a normal ejection fraction period [[slnc 3000]] new paragraph impression colon stable period'
  speak pause7 'the rhythm is regular period [[slnc 3000]] follow up in three months period'
  speak pause8 'blood pressure is well controlled period [[slnc 3000]] repeat the echo next year period';;
esac

# --- The models ------------------------------------------------------------------------
model() { [ -s "$settings/models/$2" ] || curl -sSfL -o "$settings/models/$2" "https://huggingface.co/handy-computer/$1/resolve/main/$2"; ls -l "$settings/models/$2"; }
model medasr-gguf medasr-Q8_0.gguf
case " $* " in *' everyday '*) model cohere-transcribe-2.0-nano-gguf cohere-transcribe-2.0-nano-Q8_0.gguf;; esac

bundle() { # path identifier program
  cat > "$1/Contents/Info.plist" <<X
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>$2</string><key>CFBundleExecutable</key><string>$3</string><key>CFBundleName</key><string>$3</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>
X
  codesign --force -s - "$1"
}

# --- The hands ---------------------------------------------------------------------------
hands=/tmp/RealUse.app
if [ ! -e "$hands" ]; then
  mkdir -p "$hands/Contents/MacOS"
  swiftc -O "$here/realuse.swift" -o "$hands/Contents/MacOS/realuse" || exit 1
  bundle "$hands" com.aesplin.realuse realuse
fi
case " $* " in *' sharp '*) swiftc -O "$here/display.swift" -o /tmp/display;; esac
case " $* " in *' media '*)
  mkdir -p '/tmp/Music box.app/Contents/MacOS'
  swiftc -O "$here/music.swift" -o '/tmp/Music box.app/Contents/MacOS/musicbox' && bundle '/tmp/Music box.app' com.aesplin.musicbox musicbox;;
esac
for browser in 'Google Chrome' Firefox 'Microsoft Edge'; do sudo xattr -dr com.apple.quarantine "/Applications/$browser.app" 2>/dev/null; done
cat > "$folder/firefox/user.js" <<'X'
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
X

# --- Pictures ------------------------------------------------------------------------------
rm -f "$folder/stop"
(while [ ! -e "$folder/stop" ]; do
  if [ -e "$folder/shot.req" ]; then
    name=$(cat "$folder/shot.req")
    # macOS 15 may ask a person about a program that takes pictures, on top of
    # everything else, so none are taken there.
    [ "${PICTURES:-}" = no ] || screencapture -x "$folder/shots/$name.png" "$folder/shots/$name-screen2.png" 2>/dev/null
    rm -f "$folder/shot.req"
  fi
  if [ -e "$folder/allow.req" ]; then
    # What the switch in System Settings does once a person gave their password.
    # The entry stays the one that macOS wrote, for the app that asked.
    sudo sqlite3 -cmd ".timeout 4000" "/Library/Application Support/com.apple.TCC/TCC.db" "update access set auth_value = 2 where client = '$id' and service = 'kTCCServiceAccessibility'; select 'INFO | entry in System Settings | ' || auth_value || ' ' || hex(csreq) from access where client = '$id'" >> "$folder/results.txt"
    rm -f "$folder/allow.req"
    notifyutil -p com.apple.tcc.access.changed # As macOS does then.
  fi
  if [ -e "$folder/disallow.req" ]; then
    sudo sqlite3 -cmd ".timeout 4000" "/Library/Application Support/com.apple.TCC/TCC.db" "update access set auth_value = 0 where client = '$id' and service = 'kTCCServiceAccessibility'"
    rm -f "$folder/disallow.req"
    notifyutil -p com.apple.tcc.access.changed
  fi
  sleep 0.05
done) &

# --- The app ---------------------------------------------------------------------------------
python3 - "$here/settings_store.json" "$settings/settings_store.json" "$method" <<'X'
import json, sys
s = json.load(open(sys.argv[1])); s["settings"]["paste_method"] = sys.argv[3]
json.dump(s, open(sys.argv[2], "w"))
X
hidden=(--args --start-hidden)
[ "${START:-}" = first ] && {
  rm -f "$settings/settings_store.json"; hidden=()
  # Something else is in front of the doctor, as it would be.
  echo 'Seen for' > "$folder/front.txt"; open -a TextEdit "$folder/front.txt"; sleep 3
}
rm -f "$logs"/*
open -n --stdout "$folder/app-out.txt" --stderr "$folder/app-err.txt" "$app" ${hidden[@]+"${hidden[@]}"}
for i in $(seq 1 40); do grep -q 'aesplin\|handy' "$logs"/*.log 2>/dev/null && break; sleep 0.5; done
case "${START:-}" in
  first|notallowed) ;;
  # The first start on a Mac also prepares its graphics chip, which takes these
  # slow machines most of a minute.
  *) for i in $(seq 1 90); do grep -q 'Successfully loaded transcription model' "$logs"/*.log && break; sleep 1; done; echo "model ready after $i s"; sleep 3;;
esac
open -n -W --stdout "$folder/out.txt" --stderr "$folder/err.txt" "$hands" --args "$folder" "$@" &
opened=$!
for i in $(seq 1 600); do kill -0 $opened 2>/dev/null || break; sleep 1; done
kill -0 $opened 2>/dev/null && { echo 'the hands never finished'; pkill -f RealUse.app; }
touch "$folder/stop"
echo "===== RESULTS, $method ====="; cat "$folder/results.txt"; tail -20 "$folder/err.txt" | cut -c1-300; grep '^display' "$folder/out.txt"
[ "${START:-}" = first ] && { time "$app/Contents/MacOS/aesplin" --typing-permission; echo "asked just to say whether it may type: $?"; }
echo "----- connections"; lsof -nP -i 2>/dev/null | grep -i 'aesplin\|webkit' || echo none
echo '===== LOG ====='; cat "$logs"/*.log | grep -v TRACE | cut -c1-240 > "$folder/log.txt"; if [ "${LOG:-}" = whole ]; then cat "$folder/log.txt"; else head -170 "$folder/log.txt"; echo ...; tail -110 "$folder/log.txt"; fi
for f in "$HOME/Library/Logs/DiagnosticReports"/*; do case "$f" in *esplin*|*ealuse*) echo "===== CRASH $f"; head -c 5000 "$f";; esac; done
pgrep -x aesplin >/dev/null || echo 'FAIL | Aesplin had ended by itself' | tee -a "$folder/results.txt"
pkill -x aesplin; sleep 2
grep -q '^SUMMARY' "$folder/results.txt" && ! grep -q '^FAIL' "$folder/results.txt"
