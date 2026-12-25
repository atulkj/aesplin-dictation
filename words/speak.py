# Speaks the sentences with this Mac's voices: the same recordings for every computer.
import json, os, subprocess, sys
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
medical = """
The patient is a sixty two year old woman with atrial fibrillation on apixaban five milligrams twice daily period
Impression colon no acute cardiopulmonary abnormality period
Assessment and plan colon number one comma community acquired pneumonia period start ceftriaxone one gram daily period
She denies chest pain comma shortness of breath comma palpitations comma and syncope period
Blood pressure one hundred thirty eight over eighty two comma heart rate seventy six and regular period
The left ventricular ejection fraction is estimated at fifty five to sixty percent period
Continue metoprolol succinate fifty milligrams daily and atorvastatin forty milligrams at bedtime period
There is mild aortic stenosis with a mean gradient of fourteen millimeters of mercury period
History of type two diabetes mellitus comma hypertension comma and stage three chronic kidney disease period
Creatinine is one point four comma potassium four point one comma and hemoglobin eleven point two period
New paragraph he was seen in follow up after a non ST elevation myocardial infarction period
CT of the chest shows a six millimeter nodule in the right upper lobe period
Start dapagliflozin ten milligrams daily and recheck renal function in two weeks period
No evidence of deep vein thrombosis in either lower extremity period
The abdomen is soft and non tender with normal bowel sounds period
He takes furosemide forty milligrams in the morning and spironolactone twenty five milligrams daily period
Electrocardiogram shows sinus rhythm with first degree atrioventricular block period
Open bracket reviewed with the family close bracket period
Follow up in three months or sooner if symptoms worsen period
Discontinue amiodarone because of abnormal thyroid function period
""".strip().splitlines()
letters = """
Dear colleague, thank you for referring this pleasant gentleman for an opinion about his recent fainting spells.
I would be grateful if you could arrange an exercise test and see him again in about six weeks.
We talked about the risks and benefits of the procedure, and she would like some time to think it over.
Please let me know if there is anything else that you need from our office before the end of the month.
The meeting has been moved to Thursday afternoon at half past two in the large conference room.
Could you send me the updated schedule and the list of people who are coming?
""".strip().splitlines()
have = subprocess.run(["say", "-v", "?"], capture_output=True, text=True).stdout
voices = [v for v in ["Samantha", "Daniel", "Karen", "Moira", "Rishi", "Tessa"] if any(l.startswith(v + " ") for l in have.splitlines())]
print("voices", voices)
said = {}
for kind, lines, each in [("medical", medical, 2), ("letter", letters, 2)]:
    for i, words in enumerate(lines):
        for k in range(each):
            voice = voices[(i + k * 3) % len(voices)]; name = f"{kind}-{i + 1:02}-{voice}"
            subprocess.run(["say", "-v", voice, "-r", "165", "-o", f"{out}/{name}.aiff", words], check=True)
            subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", f"{out}/{name}.aiff", f"{out}/{name}.wav"], check=True)
            os.remove(f"{out}/{name}.aiff"); said[name] = words
json.dump(said, open(f"{out}/said.json", "w"), indent=1)
print(len(said), "recordings")
