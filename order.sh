#!/bin/bash
# Scratch: an app that starts in the order Aesplin does, opened by macOS's `open`,
# by another program, and in Finder as a person does.
DB="/Library/Application Support/com.apple.TCC/TCC.db"
allow() { sudo sqlite3 "$DB" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('kTCCServiceAccessibility','$1',0,2,4,1,0,'UNUSED',0,$(date +%s));"; }
bundle() { # name program hidden
  local id=com.aesplin.probe$1; mkdir -p "/Applications/$1.app/Contents/MacOS"; cp "$2" "/Applications/$1.app/Contents/MacOS/$1"
  echo "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>$1</string><key>CFBundleName</key><string>$1</string><key>CFBundlePackageType</key><string>APPL</string>$3</dict></plist>" > "/Applications/$1.app/Contents/Info.plist"
  codesign --force -s - "/Applications/$1.app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$1.app"
}
sw_vers -productVersion
if [ "$OS" = macos-26 ]; then for f in check/*.swift; do swiftc -typecheck "$f" 2>&1 | grep -A6 'error' | head -60; done & fi
swiftc order.swift -o /tmp/order || exit 1
cat > /tmp/press.swift <<'X'
import AppKit
func key(_ c: CGKeyCode, _ f: CGEventFlags) { for d in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: c, keyDown: d)!; e.flags = f; e.post(tap: .cghidEventTap); usleep(30_000) } }
key(125, .maskCommand)
X
swiftc /tmp/press.swift -o /tmp/press
bundle Order /tmp/order ''; bundle Press /tmp/press '<key>LSUIElement</key><true/>'; allow com.aesplin.probePress
: > /tmp/order.txt
text() { open -a TextEdit; sleep 1.5; }
again() { for i in $(seq 1 20); do pgrep -xq Order || break; sleep 0.3; done; }
for extra in asks asks-on; do for policy in regular accessory; do
  text; open -n /Applications/Order.app --args $policy $extra; sleep 1; again
done; done
# Another program that has no window is opened just after it, as in the checks.
text; open -n /Applications/Order.app --args regular another-opened; sleep 0.6; open -n -W /Applications/Press.app; sleep 1; again
text; open -n /Applications/Order.app --args accessory another-opened; sleep 0.6; open -n -W /Applications/Press.app; sleep 1; again
text; /Applications/Order.app/Contents/MacOS/Order regular asks-on-started-directly & sleep 1; again
text; open -R /Applications/Order.app; sleep 1.5; open -n -g -W /Applications/Press.app; echo 'order: : opened in Finder:' >> /tmp/order.txt; sleep 2; again
cat /tmp/order.txt; pkill -x TextEdit; wait
true
