#!/bin/bash
# Scratch: what macOS lets an ordinary app do.
APP=/tmp/Probe.app
shot() {
  screencapture -x /tmp/$1.png && sips -Z 1100 -s format jpeg -s formatOptions 55 /tmp/$1.png --out /tmp/$1.jpg >/dev/null
  base64 -i /tmp/$1.jpg | fold -w 4000 | sed "s/^/SHOT $1-$OS /"
}
# Runs the probe as an app of its own (not as a child of this shell, whose permissions it would use).
probe() {
  local label="$1"; shift
  echo "--- $label"
  rm -f /tmp/out.txt
  open -g -n -W $APP --args "$@" --out /tmp/out.txt &
  local pid=$!
  for i in $(seq 1 24); do kill -0 $pid 2>/dev/null || break; sleep 0.5; done
  kill -0 $pid 2>/dev/null && { echo "(still running after 12 s)"; shot "stuck-$1"; pkill -f Probe.app; }
  cat /tmp/out.txt || true
}
grant() { # database service
  local db="/Library/Application Support/com.apple.TCC/TCC.db"; [ "$1" = user ] && db="$HOME$db"
  sudo sqlite3 "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags, last_modified) VALUES('$2','com.aesplin.probe',0,2,4,1,0,'UNUSED',0,$(date +%s));" && echo "granted $2"
}
