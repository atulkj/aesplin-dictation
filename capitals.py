# Says the end of a sentence with this Mac's voices and prints the model's raw text.
import json, subprocess, sys, wave
import numpy as np, transcribe_cpp

WORDS = """tender over the left knee period
unremarkable on examination period
swelling of both ankles period
worse with walking period
pending at the time of discharge period
well tolerated period
trivial tricuspid regurgitation period
rosuvastatin ten milligrams at bedtime period
amlodipine five milligrams daily period
sinus bradycardia with first degree block period
elevated at eight point five period
improved since the last visit period
vomiting and diarrhea period
hospital admission last year period
cancer of the colon period
dizzy when standing up period
physiotherapy twice a week period
may need a pacemaker period
advised to stop smoking period
doing well after surgery period
two weeks of antibiotics period
right bundle branch block period
fluid in both lungs period
sertraline for depression period
please call the office next week period
looking forward to seeing you period
happy to help with this period
going to be late tomorrow period""".splitlines()
NAMES = """Raynaud's phenomenon period
Cushing's syndrome period
Babinski sign was absent period
Barrett's esophagus period
Hashimoto's thyroiditis period
Lipitor forty milligrams daily period
Crestor ten milligrams daily period
Ozempic once a week period
Jardiance ten milligrams daily period
Synthroid in the morning period
Brugada syndrome period
Ontario health card period
Tuesday afternoon period
October of last year period
May fifth twenty twenty six period
Advil and Gravol period
Bell's palsy period
Ventolin as needed period
Hodgkin lymphoma period
Christmas holidays period
EMG of both arms period
Jennifer in the front office period
Google Maps period
English and French period""".splitlines()
INSIDE = []

have = subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout
voices = [v for v in ["Samantha", "Daniel", "Karen"] if any(l.startswith(v + " ") for l in have.splitlines())]
print("voices", voices)
which = sys.argv[1].split("/")[-1]
with transcribe_cpp.Model(sys.argv[1]) as model, model.session() as session:
    for kind, lines in (("word", WORDS), ("name", NAMES), ("inside", INSIDE)):
        for said in lines:
            for voice in voices:
                subprocess.run(["say", "-v", voice, "-r", "165", "-o", "x.aiff", said], check=True)
                subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", "x.aiff", "x.wav"], check=True)
                with wave.open("x.wav") as w:
                    pcm = np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768
                quiet = np.zeros(4800, np.float32)
                text = session.run(np.concatenate([quiet, pcm, quiet]), **({} if "medasr" in which else {"language": "en"})).text
                print("RAW", json.dumps({"model": which, "kind": kind, "said": said, "voice": voice, "raw": text}), flush=True)
