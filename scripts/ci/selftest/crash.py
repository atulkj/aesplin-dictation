# Prints a macOS crash report (.ips): why, and what every thread was doing.
import json
import sys

head, body = open(sys.argv[1], encoding="utf8").read().split("\n", 1)
print(head[:400])
report = json.loads(body)
for key in ("exception", "termination", "asi", "lastExceptionBacktrace", "faultingThread"):
    if key in report:
        print(key, json.dumps(report[key])[:3000])
images = [image.get("name", "?") for image in report.get("usedImages", [])]
for number, thread in enumerate(report.get("threads", [])):
    crashed = thread.get("triggered")
    print(f"--- thread {number} {thread.get('name', '')} {thread.get('queue', '')} {'CRASHED' if crashed else ''}")
    for frame in thread.get("frames", [])[: 60 if crashed else 25]:
        index = frame.get("imageIndex", -1)
        name = images[index] if 0 <= index < len(images) else "?"
        where = frame.get("symbol") or hex(frame.get("imageOffset", 0))
        print(f"    {name}  {where} + {frame.get('symbolLocation', 0)}")
