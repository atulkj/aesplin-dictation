#!/bin/bash
# Scratch: permission given and taken back while an app runs.
DB="/Library/Application Support/com.apple.TCC/TCC.db"
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
build() { # name id source
  mkdir -p "/Applications/$1.app/Contents/MacOS"; swiftc "$3" -o "/Applications/$1.app/Contents/MacOS/$1" || exit 1
  echo "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>$2</string><key>CFBundleExecutable</key><string>$1</string><key>CFBundleName</key><string>$1</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>" > "/Applications/$1.app/Contents/Info.plist"
  codesign --force -s - "/Applications/$1.app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$1.app"
}
build typist com.aesplin.typist typist.swift; allow com.aesplin.typist
for k in listen active; do build trust$k com.aesplin.trust$k trust.swift; tccutil reset Accessibility com.aesplin.trust$k >/dev/null; done
typist() { open -n -g -W /Applications/typist.app --args "$@"; }
echo > /tmp/note.txt; open -a TextEdit /tmp/note.txt; sleep 4
: > /tmp/typist.txt
typist type 6 "nothing else running"
for k in listen active; do
  open -n -g /Applications/trust$k.app --args $k $k; sleep 3
  echo "== given" >> /tmp/trust-$k.txt; allow com.aesplin.trust$k; sleep 4
  if ! grep -q 'tap made' /tmp/trust-$k.txt; then
    # It hasn't noticed: start it again, as a person would have to.
    echo "== started again" >> /tmp/trust-$k.txt; pkill -x trust$k; sleep 1; open -n -g /Applications/trust$k.app --args $k $k; sleep 3
  fi
  typist type 6 "$k, allowed"
  pid=$(pgrep -x trust$k | head -1)
  [ $k = listen ] && { typist hold $pid; typist hotkey; }
  echo "== taken back" >> /tmp/trust-$k.txt; tccutil reset Accessibility com.aesplin.trust$k
  typist type 6 "$k, just taken back"; sleep 3; typist type 4 "$k, 3 s later"
  [ $k = listen ] && { typist hotkey; }
  echo "== given again" >> /tmp/trust-$k.txt; allow com.aesplin.trust$k; sleep 3; typist type 4 "$k, given again"
  pkill -x trust$k; sleep 1; typist type 4 "$k, after it quit"
done
cat /tmp/typist.txt; cat /tmp/trust-listen.txt; cat /tmp/trust-active.txt
