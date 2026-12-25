# Speaks short dictations with this Mac's voices.
import os, subprocess, sys
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
sentences = """
The chest pain is typical period
No acute ischemic changes period
Continue apixaban period
She feels well today period
Follow up in three months period
Blood pressure is well controlled period
The echo shows normal function period
There is no edema period
Lungs are clear period
The rhythm is regular period
""".strip().splitlines()
have = subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout
voices = [v for v in ["Samantha", "Daniel", "Karen", "Moira", "Rishi", "Tessa"] if any(l.startswith(v + " ") for l in have.splitlines())]
print("voices", voices)
for i, words in enumerate(sentences):
    for voice in voices:
        name = f"{out}/{i + 1:02}-{voice}"
        subprocess.run(["say", "-v", voice, "-r", "165", "-o", name + ".aiff", words], check=True)
        subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", name + ".aiff", name + ".wav"], check=True)
        os.remove(name + ".aiff")
