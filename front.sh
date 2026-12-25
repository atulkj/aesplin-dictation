#!/bin/bash
# Scratch: Aesplin itself, started for the first time in different ways: which app is in front?
DB="/Library/Application Support/com.apple.TCC/TCC.db"; id=com.aesplin.dictation
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
tar xzf app.tgz -C /Applications; app="/Applications/Aesplin Dictation.app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
sw_vers -productVersion
swiftc front.swift -o /tmp/front || exit 1
cat > /tmp/press.swift <<'X'
import AppKit
func key(_ c: CGKeyCode, _ f: CGEventFlags) { for d in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: c, keyDown: d)!; e.flags = f; e.post(tap: .cghidEventTap); usleep(30_000) } }
key(125, .maskCommand)
X
swiftc /tmp/press.swift -o /tmp/press; mkdir -p /Applications/Press.app/Contents/MacOS; cp /tmp/press /Applications/Press.app/Contents/MacOS/Press
echo '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.aesplin.probePress</string><key>CFBundleExecutable</key><string>Press</string><key>CFBundleName</key><string>Press</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>' > /Applications/Press.app/Contents/Info.plist
codesign --force -s - /Applications/Press.app; /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f /Applications/Press.app; allow com.aesplin.probePress
rm -rf "$HOME/Library/Application Support/$id"; tccutil reset Accessibility $id
fresh() { pkill -x aesplin; sleep 1.5; rm -f "$HOME/Library/Application Support/$id/settings_store.json"; open -a TextEdit; sleep 1.5; }
fresh; echo '== warming up'; open -n "$app"; sleep 9
fresh; echo '== open -n'; /tmp/front 7 & sleep 0.7; open -n "$app"; wait
fresh; echo '== open -n, and then a program without a window'; /tmp/front 7 & sleep 0.7; open -n "$app"; sleep 1; open -n /Applications/Press.app; wait
fresh; echo '== started by another program'; /tmp/front 7 & sleep 0.7; "$app/Contents/MacOS/aesplin" >/dev/null 2>&1 & sleep 7.5
fresh; echo '== open -n --args --start-hidden'; /tmp/front 7 & sleep 0.7; open -n "$app" --args --start-hidden; wait %1 2>/dev/null; sleep 7
fresh; open -R "$app"; sleep 1.5; echo '== opened in Finder'; /tmp/front 7 & sleep 0.7; open -n -g -W /Applications/Press.app; sleep 7
screencapture -x /tmp/last.png; sips -Z 700 -s format jpeg -s formatOptions 40 /tmp/last.png --out /tmp/last.jpg >/dev/null; base64 -i /tmp/last.jpg | fold -w 4000 | sed "s/^/SHOT front-$OS /"
true
