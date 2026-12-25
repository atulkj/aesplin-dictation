#!/bin/bash
# Scratch: where Aesplin's own keys should go into the stream of events.
DB="/Library/Application Support/com.apple.TCC/TCC.db"
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
swiftc post.swift -o /tmp/post || exit 1
for n in Window Aesplin Doctor; do
  id=com.aesplin.post$n; mkdir -p "/Applications/$n.app/Contents/MacOS"; cp /tmp/post "/Applications/$n.app/Contents/MacOS/$n"
  ui=true; [ $n = Window ] && ui=false
  echo "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>$n</string><key>CFBundleName</key><string>$n</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><$ui/></dict></plist>" > "/Applications/$n.app/Contents/Info.plist"
  codesign --force -s - "/Applications/$n.app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$n.app"
  allow $id
done
: > /tmp/post.txt
note() { echo "== $*" >> /tmp/post.txt; }
run() { local app="$1"; shift; open -n -g -W "/Applications/$app.app" --args "$@"; sleep 1.2; }
open -n /Applications/Window.app --args window; sleep 4
open -n -g /Applications/Aesplin.app --args ear aesplin; sleep 2
for place in hid session annotated; do
  for how in chord flag shifted; do note "$how at $place"; run Aesplin $how $place; done
done
note "a doctor holds Control + Command, flags left to macOS"; run Doctor doctor plain
note "the same, flags set"; run Doctor doctor set
for place in hid annotated; do
  note "Command held by Aesplin at $place while the doctor presses, flags left to macOS"
  open -n -g -W /Applications/Doctor.app --args doctor plain & sleep 0.55; run Aesplin chord $place; wait
done
note "Command + V pressed by a real menu key"; osascript -e 'tell application "System Events" to keystroke "v" using command down'; sleep 1.5
cat /tmp/post.txt
