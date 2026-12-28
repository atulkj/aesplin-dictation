"""Written <-> spoken text, and one scoring form for every system."""
import re
from num2words import num2words
from whisper_normalizer.english import EnglishTextNormalizer
_N=EnglishTextNormalizer()
def n2w(s):
    s=s.replace(',','')
    if '.' in s:
        a,b=s.split('.',1); return (n2w(a) if a else 'zero')+' point '+' '.join(num2words(int(c)) for c in b)
    v=int(s)
    if 1100<=v<=2099 and v%100!=0 and len(s)==4 and (1900<=v): return num2words(v,to='year').replace('-',' ').replace(' and ',' ')
    return num2words(v).replace('-',' ').replace(' and ',' ').replace(',','')
def bp(s):
    v=int(s)
    if 110<=v<=199 and v%100>=10: return 'one '+n2w(str(v%100))
    return n2w(s)
SAY={'TAPSE':'tapsee','NSTEMI':'en stemmy','STEMI':'stemmy','CABG':'cabbage','PTCA':'P T C A','COPD':'C O P D','DOAC':'doe ack','NT-proBNP':'N T pro B N P','QTc':'Q T C','Qtc':'Q T C','A1c':'A one C','INR':'I N R','BNP':'B N P','MRI':'M R I'}
UNITS=[(r'mm\s?Hg\b','millimeters of mercury'),(r'mg/dl\b','milligrams per deciliter'),(r'mg\b','milligrams'),(r'mcg\b','micrograms'),(r'mmol\b','millimoles'),(r'ms\b|msec\b','milliseconds'),(r'mm\b','millimeters'),(r'cm\b','centimeters'),(r'ml\b|mL\b','milliliters'),(r'cc\b','C C'),(r'kg\b','kilograms'),(r'bpm\b','beats per minute'),(r'm per second','meters per second'),(r'm/sec\b|m/s\b','meters per second')]
ABB=[(r'\bb\.?\s?i\.?\s?d\b\.?','twice daily'),(r'\bt\.?\s?i\.?\s?d\b\.?','three times daily'),(r'\bq\.?\s?i\.?\s?d\b\.?','four times daily'),(r'\bq\.?\s?h\.?\s?s\b\.?','at bedtime'),(r'\bq\.\s?(?:daily|day|d)\b\.?','daily'),(r'\bq\.\s?(\d+)\s?h(?:ours|r|rs)?\b\.?',r'every \1 hours'),(r'\bp\.\s?r\.\s?n\b\.?','as needed'),(r'\bprn\b','as needed'),(r'\bp\.\s?o\b\.?','by mouth'),(r'\bI\.\s?V\.','IV'),(r'\bh\.\s?s\.','at bedtime'),(r'\bw/o\b','without'),(r'\bvs\.','versus'),(r'(?-i:\bDr\.)','Doctor'),(r'(?-i:\bMr\.)','Mister'),(r'(?-i:\bMrs\.)','Missus'),(r'(?-i:\bMs\.)','Miss'),(r'(?-i:\bNo\.)\s(?=\d)','number '),(r'#\s?(?=\d)','number ')]
def spoken(t):
    """Plain written sentence -> what a person would say, as words."""
    for a,b in ABB: t=re.sub(a,b,t,flags=re.I if a!=r'\bI\.\s?V\.' else 0)
    t=re.sub(r'(\d+)\s?-\s?(year|month|week|day|hour|minute|pound|vessel|French|gauge|beat)',r'\1 \2',t); t=re.sub(r'(year|month)s?-old',r'\1 old',t)
    t=re.sub(r'\b(\d{2,3})\s?/\s?(\d{2,3})\s?(?=mg\b)',lambda m:n2w(m[1])+' over '+n2w(m[2])+' ',t)
    t=re.sub(r'\b(\d{2,3})\s?/\s?(\d{2,3})\b',lambda m:bp(m[1])+' over '+n2w(m[2]),t)
    t=re.sub(r'(\d)\s?%',r'\1 percent',t)
    for a,b in UNITS: t=re.sub(r'(?<=[\d\s])'+a,' '+b,t)
    t=re.sub(r'(\d)\s?-\s?(\d)',r'\1 to \2',t)
    t=re.sub(r'\b(\d{1,3}(?:,\d{3})+|\d*\.\d+|\d+)(st|nd|rd|th)\b',lambda m:num2words(int(m[1].replace(",","")),to='ordinal').replace('-',' '),t)
    t=re.sub(r'(?<![A-Za-z])(\d{1,3}(?:,\d{3})+|\d*\.\d+|\d+)',lambda m:' '+n2w(m[1])+' ',t)
    t=re.sub(r'&',' and ',t); t=re.sub(r'\+',' plus ',t); t=re.sub(r'=',' equals ',t)
    return re.sub(r'\s+',' ',t).strip()
def for_voice(t):
    """Spoken words -> text for the speech synthesiser (letters spelled out)."""
    for k,v in SAY.items(): t=re.sub(r'\b'+re.escape(k)+r'\b',v,t)
    def ac(m):
        w=m[0]
        return w if len(w)>5 else ' '.join(w)
    t=re.sub(r"\b[A-Z][A-Z0-9]{1,4}\b",ac,t)
    t=re.sub(r"\b([A-Z]) ([A-Z]) s\b",r"\1 \2's",t)
    return re.sub(r'\s+',' ',t).strip()
POST=[(r'\b(?:millimeters?|mm)(?: of)? mercury\b|\bmm hg\b','mmhg'),(r'(?<=[a-z]{3})isation(s?)\b',r'ization\1'),(r'\bmilligrams?\b|\bmgs\b','mg'),(r'\bmicrograms?\b|\bug\b','mcg'),(r'\bmillimoles?\b','mmol'),(r'\bmilliseconds?\b|\bmsec\b|\bmsecs\b','ms'),(r'\bmillimeters?\b','mm'),(r'\bsquare centimeters?\b|\bcm2\b|\bcentimeters? squared\b|\bcentimeters? square\b|\bsq cm\b|\bcm sq\b|\bcm²','cm squared'),(r'\bcentimeters?\b','cm'),(r'\bmilliliters?\b|\bmls\b','ml'),(r'\bkilograms?\b|\bkgs\b','kg'),(r'\bmeters? persecond\b|\bm persecond\b|\bm s\b|\bm sec\b','m persecond'),(r'\bcm persecond\b|\bcentimeters? persecond\b','cm persecond'),(r'\bbeats? per minute\b|\bbeats? a minute\b','bpm'),(r'\bmmol l\b','mmol per liter'),(r'\bmg dl\b|\bmg per deciliter\b','mg per dl'),
 (r'\bpercent\b','%'),(r'(\d) %',r'\1%'),(r'\bfollow up\b','followup'),(r'\bfollow ups\b','followups'),(r'\bcheck up\b','checkup'),(r'\belectrocardiograms?\b|\bekgs?\b|\becgs?\b','ecg'),(r'\bcath\b','catheterization'),(r'\bechocardiogram\b','echocardiogram'),(r'\bdr\b','doctor'),(r'\bmr\b','mister'),(r'\bmrs\b','missus'),(r'\bversus\b|\bv s\b','vs'),(r'\bnumber (?=\d)',''),(r'\btapsee\b|\btapsy\b|\btapsi\b','tapse'),(r'\bby pap\b','bipap'),(r'\bpro bnp\b','probnp'),(r'\bnt probnp\b|\bnt pro bnp\b|\bntprobnp\b','ntprobnp'),(r'\bhba1c\b|\bhemoglobin a1 c\b|\bhemoglobin a 1 c\b|\bhemoglobin a1c\b','hemoglobin a1c'),(r'\bqt c\b','qtc'),(r'\btwo times (?:a day|daily)\b|\btwice (?:a|per) day\b|\bbid\b','twice daily'),(r'\bthree times (?:a|per) day\b|\btid\b|\b3 times daily\b|\b3 times a day\b','3 times daily'),(r'\bonce (?:a|per) day\b|\bonce daily\b|\bqd\b','daily'),(r'\bpo\b','by mouth'),(r'\bprn\b','as needed'),(r'\bqhs\b','at bedtime'),(r'\bw o\b','without')]
def _pre(s):
    s=re.sub(r'\bper cent\b','percent',s,flags=re.I); s=re.sub(r',?\s*\b(?:mm|millimet(?:er|re)s?)\b,?\s*(?:of\s+)?mercury\b',' mmhg',s,flags=re.I)
    s=re.sub(r'<[^>]*>',' ',s); s=re.sub(r'\{[^}]*\}',' ',s)
    s=s.replace('[',' ').replace(']',' ').replace('(',' ').replace(')',' ').replace('\u2581',' ')
    s=re.sub(r'\b(?:[A-Za-z]\.){2,}',lambda m:m[0].replace('.','')+' ',s); s=re.sub(r'\b(?:[A-Z] )+[A-Z]\b',lambda m:m[0].replace(' ',''),s)
    s=re.sub(r'\bcm\s?(?:2|\^2|²)(?![\d.])',' cm squared ',s); s=re.sub(r'(?<![\w.])[-\u2212](?=\d)','minus ',s)
    s=re.sub(r'\bA ?(?:1|one) ?C\b','a1c',s,flags=re.I); s=re.sub(r'\bper seconds?\b|/ ?s(?:ec)?\b',' persecond ',s,flags=re.I); s=re.sub(r'(?<=\d)\s?mm\b(?!\s?hg)',' millimeters ',s,flags=re.I); s=re.sub(r'(?<=\d)\s?m\b(?= )',' meters ',s)
    s=re.sub(r'(\d)\s?/\s?(\d)',r'\1 over \2',s); s=re.sub(r'(?<=\d)\s?-\s?(?=\d)',' to ',s); s=re.sub(r'mm\s?Hg',' mmhg ',s,flags=re.I)
    s=re.sub(r'(\d)(mg|mcg|mm|cm|ms|ml|kg|mmhg|bpm)\b',r'\1 \2',s,flags=re.I); s=re.sub(r'(?<=[A-Za-z])/(?=[A-Za-z])',' ',s); s=re.sub(r'(?<=[A-Za-z])-(?=[A-Za-z0-9])',' ',s)
    return s
_single=re.compile(r'\b(?:[b-hj-z]|a(?= [b-hj-z]\b))(?: (?:[a-z]))+\b')
def canon(s):
    s=_N(_pre(s)); s=re.sub(r'(?<![\w.])-(?=\d)','minus ',s); s=re.sub(r'(?<=\d)over(?=\d)',' over ',s)
    s=re.sub(r'(\d+) point (\d(?: \d)*)',lambda m:m[1]+'.'+m[2].replace(' ',''),s)
    for a,b in POST: s=re.sub(a,b,s)
    s=re.sub(r'\ba 1 c\b|\ba1 c\b|\ba one c\b','a1c',s)
    s=re.sub(r'\b(\d[\d.]*) (mg|mcg|mm|cm|ms|ml|kg|bpm|mmhg) to (\d[\d.]*) \2\b',r'\1 to \3 \2',s); s=re.sub(r'\b(\d[\d.]*)% to (\d[\d.]*)%',r'\1 to \2%',s)
    return re.sub(r'\s+',' ',s).strip()
COMMAND_WORDS=re.compile(r'\b(?:period|comma|colon|semicolon|new paragraph|new line|newline|question mark|open parenthesis|close parenthesis)\b',re.I)
def harmonise(r,h):
    """Treat 'non obstructive' and 'nonobstructive' as equal, both ways."""
    R,H=r.split(),h.split()
    def join(A,other):
        out=[];i=0
        while i<len(A):
            if i+1<len(A) and A[i]+A[i+1] in other and A[i]+A[i+1] not in ('to',): out.append(A[i]+A[i+1]); i+=2
            else: out.append(A[i]); i+=1
        return out
    hs=set(H); R2=join(R,hs); rs=set(R2); H2=join(H,rs)
    return ' '.join(R2),' '.join(H2)
if __name__=='__main__':
    for t in ['Digoxin 0.125 mg daily.','Blood pressure is 138/76 with a heart rate of 62.','Sacubitril valsartan was increased to 49/51 mg twice daily.','The aortic valve area is 0.8 cm squared with a peak velocity of 4.2 m per second.','NT-proBNP was 1850.','The TAPSE is 14 mm','LDL cholesterol is 1.4 mmol per litre.','He is a 60-year-old man on aspirin 81 mg p.o. q.d. with LVEF 35-40%.','Her hemoglobin A1c is 7.2 percent.','The QTc is 478 ms.','Right ventricular systolic pressure is 48 mmHg.']:
        s=spoken(t); print(t,'|',s,'|',for_voice(s),'|',canon(s),'|',canon(t))
