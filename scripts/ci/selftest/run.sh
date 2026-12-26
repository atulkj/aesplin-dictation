#!/bin/bash
# TEMPORARY. Runs the app's self-test (src-tauri/src/selftest.rs) on this Mac's
# desktop and prints what it found. Exits with 0 only if every check passed.
#   run.sh "path/to/Aesplin Dictation.app" folder
set -u
app=$1; folder=$2
here=$(cd "$(dirname "$0")" && pwd)
id=com.aesplin.dictation
settings="$HOME/Library/Application Support/$id"
logs="$HOME/Library/Logs/$id"
mkdir -p "$folder/speech" "$folder/shots"
folder=$(cd "$folder" && pwd)
results="$folder/results.txt"

[ -e "$settings" ] && { echo "$settings already exists: this isn't a clean Mac"; exit 1; }
mkdir -p "$settings" "$logs"
cp "$here/settings_store.json" "$settings/settings_store.json"

# --- What a doctor allows in System Settings ---------------------------------
sudo sqlite3 "/Library/Application Support/com.apple.TCC/TCC.db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$id',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "allowed typing"

# --- The lessons and the made-up notes, spoken by this Mac's voices -----------
# list.txt has one a line: lesson|voice|word|file, or
# note|voice|medical or everyday|file|text.
words=('Mansouri' 'Obicetrapib' 'Dr. Borg' 'Farapulse')
lesson=('150|%s' '185|%s' '165|We talked about %s again this morning.' '180|Please send the %s report to me today.'
  '195|We talked about %s again this morning.' '155|Please send the %s report to me today.') # The last two only if it sounded different each time.
notes=(
  'medical|165|Mr. Mansouri was seen in the clinic today period He denies chest pain comma shortness of breath and palpitations period I will see Mr. Mansouri again in six months period'
  'medical|175|He was started on Obicetrapib ten milligrams once daily period There are no side effects from Obicetrapib period His blood pressure was one hundred and thirty over eighty period'
  'medical|165|She was referred by Dr. Borg for atrial fibrillation period We discussed Farapulse ablation comma and she would like to go ahead period next line Copy to Dr. Borg period'
  'medical|190|Impression colon next line There is no Farapulse complication period Mansouri was not dizzy period Plan colon next line Hold Obicetrapib for one week period'
  'everyday|165|Dear Dr. Borg, thank you for seeing Mr. Mansouri last week. He is doing well after the Farapulse procedure.'
  'everyday|175|Please call Mansouri about the Obicetrapib study, and send a copy of the letter to Dr. Borg.'
  'medical|175|The patient is a seventy two year old man with hypertension and dyslipidemia period He denies chest pain comma shortness of breath and palpitations period On examination the blood pressure was normal period Continue empagliflozin and evolocumab period'
  'everyday|175|Thank you for your letter. I agree that the meeting should be moved to Thursday afternoon, and I will bring the new schedule with me.'
)
speak() { # voice rate text file
  say -v "$1" -r "$2" -o "$folder/said.aiff" "$3" && afconvert -f WAVE -d LEI16@16000 -c 1 "$folder/said.aiff" "$folder/speech/$4"
}
for voice in Samantha Daniel; do
  for w in "${!words[@]}"; do
    for n in "${!lesson[@]}"; do
      file="$voice-lesson-$w-$n.wav"
      text=$(printf "${lesson[$n]#*|}" "${words[$w]}")
      speak "$voice" "${lesson[$n]%%|*}" "$text" "$file" && echo "lesson|$voice|${words[$w]}|$file" >> "$folder/speech/list.txt"
    done
  done
  for n in "${!notes[@]}"; do
    IFS='|' read -r mode rate text <<< "${notes[$n]}"
    file="$voice-note-$n.wav"
    speak "$voice" "$rate" "$text" "$file" && echo "note|$voice|$mode|$file|$text" >> "$folder/speech/list.txt"
  done
done
wc -l "$folder/speech/list.txt"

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
open -n -W --env "AESPLIN_SELFTEST=$folder" --stdout "$folder/app-out.txt" --stderr "$folder/app-err.txt" "$app" --args --start-hidden &
opened=$!
for i in $(seq 1 1500); do kill -0 $opened 2>/dev/null || break; sleep 1; done
kill -0 $opened 2>/dev/null && { echo 'still running after 25 minutes'; pkill -x aesplin; }
touch "$folder/stop"; sleep 1; kill $box 2>/dev/null

echo '===== RESULTS ====='; cat "$results"
echo '===== OUTPUT ====='; tail -40 "$folder/app-err.txt" | cut -c1-300
echo '===== LOG ====='; tail -c 30000 "$logs/aesplin.log" | cut -c1-260
passed=$(grep -c '^PASS |' "$results"); failed=$(grep -c '^FAIL |' "$results")
echo "===== $passed passed, $failed failed ====="
grep -q '^SUMMARY |' "$results" && [ "$failed" = 0 ] && [ "$passed" -gt 0 ]
