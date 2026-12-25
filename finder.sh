#!/bin/bash
# Scratch: pasted text in Finder; an app that starts itself again.
DB="/Library/Application Support/com.apple.TCC/TCC.db"
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
bundle() { # name program hidden
  local id=com.aesplin.probe$1; mkdir -p "/Applications/$1.app/Contents/MacOS"; cp "$2" "/Applications/$1.app/Contents/MacOS/$1"
  echo "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>$1</string><key>CFBundleName</key><string>$1</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><$3/></dict></plist>" > "/Applications/$1.app/Contents/Info.plist"
  codesign --force -s - "/Applications/$1.app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$1.app"
}
sw_vers -productVersion
swiftc finder.swift -o /tmp/finder & swiftc again.swift -o /tmp/again & wait
bundle Hands /tmp/finder true; allow com.aesplin.probeHands
bundle Again /tmp/again false
: > /tmp/again.txt
for when in active behind; do for way in spawn open; do
  open -n /Applications/Again.app --args first $way $when; sleep 3
  [ $when = behind ] && { open -a TextEdit; sleep 1; }
  for i in $(seq 1 24); do grep -q "second $way $when: in front" /tmp/again.txt && break; sleep 0.5; done
done; done
cat /tmp/again.txt; pkill -x TextEdit
(for i in $(seq 1 1200); do for f in /tmp/shot-*.req; do [ -e "$f" ] && { n=$(basename "$f" .req); screencapture -x "/tmp/$n.png"; rm -f "$f"; }; done; [ -e /tmp/done ] && break; sleep 0.05; done) &
open -n -W --stdout /tmp/finder.txt --stderr /tmp/finder-err.txt /Applications/Hands.app; touch /tmp/done
cat /tmp/finder.txt /tmp/finder-err.txt
for f in /tmp/shot-*.png; do n=$(basename "$f" .png); sips -Z 700 -s format jpeg -s formatOptions 40 "$f" --out "/tmp/$n.jpg" >/dev/null; base64 -i "/tmp/$n.jpg" | fold -w 4000 | sed "s/^/SHOT $n-$OS /"; done
true
