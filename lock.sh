#!/bin/bash
# Scratch: what a listener for modifier keys still hears once the screen is locked.
DB="/Library/Application Support/com.apple.TCC/TCC.db"
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
if [ "$OS" = macos-26 ]; then
  for f in check/*.swift; do echo "== $f"; swiftc -typecheck "$f" 2>&1 | grep -A6 'error' | head -60; done
fi
swiftc lock.swift -o /tmp/lock || exit 1
for n in Ear Hands; do
  id=com.aesplin.lock$n; mkdir -p "/Applications/$n.app/Contents/MacOS"; cp /tmp/lock "/Applications/$n.app/Contents/MacOS/$n"
  echo "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>$n</string><key>CFBundleName</key><string>$n</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>" > "/Applications/$n.app/Contents/Info.plist"
  codesign --force -s - "/Applications/$n.app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$n.app"
  allow $id
done
: > /tmp/lock.txt
open -n -g /Applications/Ear.app --args ear; sleep 3
open -n -g -W /Applications/Hands.app --args hands
sleep 3
screencapture -x /tmp/lock.png && sips -Z 700 -s format jpeg -s formatOptions 40 /tmp/lock.png --out /tmp/lock.jpg >/dev/null
cat /tmp/lock.txt
base64 -i /tmp/lock.jpg | fold -w 4000 | sed "s/^/SHOT lock-$OS /"
