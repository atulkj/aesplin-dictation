# Says the end of a sentence with this Mac's voices and prints MedASR's raw text.
import json, subprocess, sys, wave
import numpy as np, transcribe_cpp

WORDS = """clear to auscultation period
mild shortness of breath period
soft and non tender period
denies chest pain period
metoprolol twenty five milligrams twice daily period
apixaban five milligrams twice daily period
normal left ventricular function period
moderate mitral regurgitation period
shortness of breath on exertion period
atrial fibrillation with rapid ventricular response period
hypertension and diabetes period
bilateral leg swelling period
severe aortic stenosis period
increased to fifty milligrams daily period
reports palpitations at night period
stable since last visit period
continue the current dose period
chest pain for two days period
blood pressure of one twenty over eighty period
follow up in three months period
trace pedal edema period
echocardiogram next week period
because of dizziness period
clear to auscultation
mild shortness of breath
the lungs are clear period
has no chest pain period
was started on aspirin period""".splitlines()
NAMES = """Doppler showed no clot period
Doppler ultrasound of the legs period
Holter monitor for two days period
Parkinson's disease period
Crohn's disease and anemia period
Alzheimer's disease period
Lasix forty milligrams daily period
Entresto twice daily period
Eliquis five milligrams twice daily period
Xarelto twenty milligrams daily period
Plavix and aspirin period
Tylenol as needed period
Coumadin for a mechanical valve period
Wenckebach on the monitor period
Valsalva maneuver period
Swan-Ganz catheter period
Toronto General Hospital period
Canadian guidelines period
Monday morning period
December of last year period
Smith in cardiology period
Marfan syndrome period
Foley catheter period
Graves disease period
Lyme disease period
Takotsubo cardiomyopathy period
Wolff-Parkinson-White syndrome period
MRI of the heart period
ECG shows sinus rhythm period
CT of the chest period""".splitlines()
INSIDE = """the carotid Doppler was normal period
we arranged a Holter monitor period
she has Parkinson's disease period
he takes Lasix and Entresto period
he takes Eliquis and Tylenol period
she lives in Toronto period
there was Wenckebach on the monitor period
she was seen on Monday period
there is Crohn's disease period
a Foley catheter was placed period""".splitlines()

have = subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout
voices = [v for v in ["Samantha", "Daniel", "Karen", "Moira", "Rishi", "Tessa"] if any(l.startswith(v + " ") for l in have.splitlines())]
print("voices", voices)
with transcribe_cpp.Model(sys.argv[1]) as model, model.session() as session:
    for kind, lines in (("word", WORDS), ("name", NAMES), ("inside", INSIDE)):
        for said in lines:
            for voice in voices:
                subprocess.run(["say", "-v", voice, "-r", "165", "-o", "x.aiff", said], check=True)
                subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", "x.aiff", "x.wav"], check=True)
                with wave.open("x.wav") as w:
                    pcm = np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768
                quiet = np.zeros(4800, np.float32)
                text = session.run(np.concatenate([quiet, pcm, quiet])).text
                print("RAW", json.dumps({"kind": kind, "said": said, "voice": voice, "raw": text}), flush=True)
