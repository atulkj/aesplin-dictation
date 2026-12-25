# speak FOLDER: says each dictation with this Mac's voices, with a pause in which
# the microphone sends nothing, as long as the app leaves it.
# check APP FOLDER: has the app write them, and looks for what nobody said.
import collections, json, os, re, subprocess, sys, wave
# first half, second half, how often "echo" is said, slashes
SAID = {
    "slash": ("", "I am going to prescribe Entresto twenty four slash twenty six milligrams twice daily period", 0, 1),
    "or": ("no edema comma", "no chest pain and slash or shortness of breath period", 0, 1),
    "date": ("seen on twelve slash twenty five slash twenty twenty six period", "follow up in three months period", 0, 2),
    "rhythm": ("the heart rate is regular period", "continue apixaban five milligrams twice daily period", 0, 0),
    "pain": ("she has no chest pain period", "echo in six months period", 1, 0),
    "lungs": ("the lungs are clear period", "I am going to prescribe Entresto twenty four slash twenty six milligrams twice daily period", 0, 1),
    "well": ("the patient feels well today", "metoprolol twenty five milligrams twice daily", 0, 0),
    "echo": ("echo shows a normal ejection fraction period", "new paragraph impression colon stable period", 1, 0),
    "months": ("the rhythm is regular period", "follow up in three months period", 0, 0),
    "repeat": ("blood pressure is well controlled period", "repeat the echo next year period", 1, 0),
}
RATE = 16000
def sound(path):
    with wave.open(path) as w: s = w.readframes(w.getnframes())
    loud = [i for i in range(0, len(s) - 1, 2) if abs(int.from_bytes(s[i:i + 2], "little", signed=True)) > 200]
    return s[loud[0]:loud[-1] + 2]
if sys.argv[1] == "speak":
    out = sys.argv[2]; os.makedirs(out, exist_ok=True)
    have = subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout
    voices = [v for v in ["Samantha", "Daniel", "Karen", "Moira", "Rishi", "Tessa"] if any(l.startswith(v + " ") for l in have.splitlines())]
    print("voices", voices)
    silence = lambda ms: bytes(2 * RATE * ms // 1000)
    for name, (first, second, _, _) in SAID.items():
        for voice in voices:
            halves = []
            for words in (first, second):
                if not words: continue
                subprocess.run(["say", "-v", voice, "-r", "165", "-o", "x.aiff", words], check=True)
                subprocess.run(["afconvert", "-f", "WAVE", "-d", f"LEI16@{RATE}", "-c", "1", "x.aiff", "x.wav"], check=True)
                halves.append(sound("x.wav"))
            with wave.open(f"{out}/{name}-{voice}.wav", "wb") as w:
                w.setnchannels(1); w.setsampwidth(2); w.setframerate(RATE)
                w.writeframes(silence(300) + silence(900).join(halves) + silence(450))
else:
    app, clips = sys.argv[2:4]
    count = collections.Counter()
    for file in sorted(os.listdir(clips)):
        name = file.split("-")[0]; _, _, echoes, slashes = SAID[name]
        r = subprocess.run([app, "--transcribe-file", os.path.join(clips, file), "--model", "handy-computer/medasr-gguf/medasr-Q8_0.gguf", "--json"], capture_output=True, timeout=120)
        lines = [l for l in r.stdout.decode("utf8", "replace").splitlines() if l.startswith("{")]
        text = json.loads(lines[-1])["text"] if lines else "NOTHING " + r.stderr.decode("utf8", "replace")[-300:]
        words = re.findall(r"[a-z0-9]+", text.lower())
        stray = bool(re.search(r"[\[\]_]", text)) or any(w in ("e", "o", "ch", "cho", "ech", "eo") for w in words) or words.count("echo") > echoes
        lost = words.count("echo") < echoes
        spaces = " /" in text or "/ " in text
        count.update(clips=1, stray=stray, lost=lost, spaces=spaces, slashes=text.count("/"), dictated=slashes)
        print("STRAY " if stray else "LOST  " if lost else "SPACES" if spaces else "ok    ", file[:-4], "|", repr(text))
    print("RESULT", dict(count))
