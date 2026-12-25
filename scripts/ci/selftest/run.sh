#!/bin/bash
# Runs the app's self-test (src-tauri/src/selftest.rs) on this Mac's desktop and
# prints what it found. Exits with 0 only if every check passed.
#   run.sh "path/to/Aesplin Dictation.app" folder
set -u
app=$1; folder=$2
here=$(cd "$(dirname "$0")" && pwd)
id=com.aesplin.dictation
settings="$HOME/Library/Application Support/$id"
logs="$HOME/Library/Logs/$id"
web="$HOME/Library/WebKit/$id"
caches="$HOME/Library/Caches/$id"
old_log='OLDLOG platypus canary'
mkdir -p "$folder/speech" "$folder/shots"
folder=$(cd "$folder" && pwd)
results="$folder/results.txt"
result() { # ok name detail
  if [ "$1" = 0 ]; then echo "PASS | $2 | $3"; else echo "FAIL | $2 | $3"; fi >> "$results"
}

# --- What an update from an older version would find -------------------------
[ -e "$settings" ] && { echo "$settings already exists: this isn't a clean Mac"; exit 1; }
mkdir -p "$settings" "$logs"
cp "$here/settings_store.json" "$settings/settings_store.json"
for name in handy.log handy_2026-12-14_10-00-00.log; do
  echo "[2026-12-14][10:00:00][enigo][DEBUG] $old_log" > "$logs/$name"
done

# The macOS 27 build machines have no graphics that WebKit can draw with, so every
# web view stays blank there, Safari's too, unless WebKit is told to draw without.
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 27 ] && defaults write -g WebKitDebugAcceleratedDrawingEnabled -bool false

# --- What a doctor allows in System Settings ---------------------------------
for service in kTCCServiceAccessibility; do
  sudo sqlite3 "/Library/Application Support/com.apple.TCC/TCC.db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('$service','$id',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "allowed $service"
done

# --- The spoken note, the text box and the pictures ---------------------------
note='Impression colon no acute ischemic changes period next line the patient was started on apixaban five milligrams twice daily period'
n=0
for voice in Samantha Daniel Karen Alex; do
  n=$((n + 1))
  say -v "$voice" -r 165 -o "$folder/speech/$n.aiff" "$note" || continue
  afconvert -f WAVE -d LEI16@16000 -c 1 "$folder/speech/$n.aiff" "$folder/speech/$n-$voice.wav"
done
ls -l "$folder/speech"
swiftc -O "$here/box.swift" -o "$folder/box"
swiftc -O "$here/clip.swift" -o "$folder/clip"
"$folder/clip" "$folder" > "$folder/clip-out.txt" 2>&1 &
"$folder/box" "$folder" > "$folder/box-out.txt" 2>&1 &
box=$!
for i in $(seq 1 60); do [ -e "$folder/box.json" ] && break; sleep 0.5; done
[ -e "$folder/box.json" ] || { cat "$folder/box-out.txt"; echo 'The text box never opened'; exit 1; }
(while [ ! -e "$folder/stop" ]; do
  if [ -e "$folder/shot.req" ]; then screencapture -x "$(cat "$folder/shot.req")"; rm -f "$folder/shot.req"; fi
  sleep 0.05
done) &

# --- The app -------------------------------------------------------------------
# Through `open`, so that macOS asks what the app itself is allowed, not this
# shell. As at sign-in: the main window stays closed.
started=$(date +%s)
open -n -W --env "AESPLIN_SELFTEST=$folder" --env "AESPLIN_SELFTEST_LOGS=$logs" ${MENUS:+--env "AESPLIN_SELFTEST_MENUS=$MENUS"} \
  --stdout "$folder/app-out.txt" --stderr "$folder/app-err.txt" "$app" --args --start-hidden &
opened=$!
for i in $(seq 1 1080); do kill -0 $opened 2>/dev/null || break; sleep 1; done
kill -0 $opened 2>/dev/null && { echo 'still running after 18 minutes'; pkill -x aesplin; }
# macOS takes a while to write a crash report.
ended_at=$(date +%s)
if ! grep -q '^SUMMARY |' "$results"; then
  for i in $(seq 1 60); do ls "$HOME/Library/Logs/DiagnosticReports" 2>/dev/null | grep -qi aesplin && break; sleep 1; done
  sleep 2
  sudo log show --last 3m --style compact --predicate '(process == "launchd" OR process == "ReportCrash" OR process == "runningboardd" OR process == "osanalyticshelper") AND eventMessage CONTAINS[c] "aesplin"' 2>/dev/null | cut -c1-400 | tail -60 > "$folder/end.txt"
fi
crashes=$(ls "$HOME/Library/Logs/DiagnosticReports" 2>/dev/null | grep -i aesplin)
[ -z "$crashes" ]; result $? 'the app ends without crashing' "after $((ended_at - started)) s; crash reports: ${crashes:-none}"
ended=$(grep -c '^SUMMARY |' "$results")
[ "$ended" = 1 ]; result $? 'the self-test ran to its end' "$(grep '^SUMMARY |' "$results")"
touch "$folder/stop"; sleep 1; kill $box 2>/dev/null

# --- What it left on disk --------------------------------------------------------
everything=("$settings" "$logs" "$web" "$caches" "$HOME/Library/Preferences/$id.plist" "$HOME/Library/HTTPStorages/$id" "$HOME/Library/Saved Application State/$id.savedState")
# What could hold dictations: not the web view's copy of the app's own pages,
# which have clinical words in them.
records=("$settings" "$logs" "$HOME/Library/Preferences/$id.plist")
found() { # text folder... : the files that hold it, as plain text or as UTF-16
  local text=$1; shift
  find "$@" -type f -size -100M 2>/dev/null -print0 | xargs -0 python3 -c '
import sys
plain, wide = sys.argv[1].lower().encode(), sys.argv[1].lower().encode("utf-16-le")
for name in sys.argv[2:]:
    data = open(name, "rb").read().lower()
    if plain in data or wide in data: print(name)' "$text"
}
files() { find "$@" -type f 2>/dev/null | wc -l | tr -d ' '; }
for known in 'Using paste method: Direct' dapagliflozin; do
  where=$(found "$known" "${records[@]}")
  [ -n "$where" ]; result $? "on disk: the search works (finds \"$known\")" "$where"
done
for text in Zebrafinch quagmire "$old_log"; do
  where=$(found "$text" "${everything[@]}")
  [ -z "$where" ]; result $? "on disk: no \"$text\" in any file of the app" "$(files "${everything[@]}") files searched; found in: $where"
done
for text in 'chest pain' ischemic apixaban 'Seen for'; do
  where=$(found "$text" "${records[@]}")
  [ -z "$where" ]; result $? "on disk: no \"$text\" in the logs, settings and history" "$(files "${records[@]}") files searched; found in: $where"
done
typed=$(grep -hE '\[enigo[^]]*\]\[(DEBUG|INFO|TRACE)\]' "$logs"/* | head -1)
[ -z "$typed" ]; result $? 'on disk: the typing library logged nothing' "first: $typed"

# --- Report ------------------------------------------------------------------------
echo '===== RESULTS ====='; cat "$results"
echo '===== OUTPUT ====='; tail -5 "$folder/box-out.txt"; tail -40 "$folder/app-out.txt" | cut -c1-300; tail -40 "$folder/app-err.txt" | cut -c1-300
echo '===== LOG ====='; tail -c 60000 "$logs/aesplin.log" | cut -c1-260
[ -e "$folder/end.txt" ] && { echo '===== WHY IT ENDED ====='; cat "$folder/end.txt"; }
for f in "$HOME/Library/Logs/DiagnosticReports"/*esplin*; do [ -e "$f" ] && { echo "===== CRASH $f"; python3 "$here/crash.py" "$f"; }; done
passed=$(grep -c '^PASS |' "$results"); failed=$(grep -c '^FAIL |' "$results")
echo "===== $passed passed, $failed failed ====="
[ "$ended" = 1 ] && [ "$failed" = 0 ] && [ "$passed" -gt 0 ]
