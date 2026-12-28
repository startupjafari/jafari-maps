# Всё собранное — в один файл: тема на строку
import json,re,glob,os,sys,time
from q import q
P='PREFIX wdt: <http://www.wikidata.org/prop/direct/> PREFIX wd: <http://www.wikidata.org/entity/> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> '
def ask(s):
    for t in range(6):
        try: return q(P+s,t=120).splitlines()[1:]
        except Exception as e: err=e; time.sleep(4+6*t)
    raise err
ROOT={'land':'Q6256 Q3624078','town':'Q486972','mountain':'Q8502','volcano':'Q8072','river':'Q4022','lake':'Q23397','island':'Q23442','sea':'Q165 Q9430','desert':'Q8514','waterfall':'Q34038','person':'Q5','building':'Q41176','range':'Q46831','glacier':'Q35666','canyon':'Q150784'}
if not os.path.exists('kinds.json'):
    K={}
    for k,r in ROOT.items():
        for l in ask('SELECT DISTINCT ?t WHERE { VALUES ?r { '+' '.join('wd:'+x for x in r.split())+' } ?t wdt:P279* ?r }'): K.setdefault(re.search(r'Q\d+',l).group(),[]).append(k)
    json.dump(K,open('kinds.json','w'))
K=json.load(open('kinds.json'))
items=json.load(open('items.json'))
D={i:{'q':int(i[1:]),'n':n,'label':{},'desc':{},'names':{},'text':{},'facts':{}} for i,n in items.items()}
lit=re.compile(r'^"(.*)"@(ru|kk|en)$')
def un(s): return s.replace('\\"','"').replace('\\\\','\\')
def rows(k):
    for f in glob.glob(f'raw/{k}-*.tsv'):
        for l in open(f).read().split('\n')[1:]:
            if l: yield l.split('\t')
Q=lambda s:re.search(r'Q\d+',s)
for r in rows('art'):
    m=lit.match(r[2]); d=D[Q(r[0]).group()]
    if m: (d['names'].setdefault(m[2],[]).append(un(m[1])), d.setdefault('title',{}).__setitem__(m[2],un(m[1])))
for k in('label','alias','desc'):
    for r in rows(k):
        m=lit.match(r[1]); d=D[Q(r[0]).group()]
        if not m: continue
        if k=='alias': d['names'].setdefault(m[2],[]).append(un(m[1]))
        else: d[k][m[2]]=un(m[1])
out=set()
for r in rows('link'):
    p=r[1].rsplit('/',1)[1][:-1]; v=Q(r[2].rsplit('/',1)[-1])
    if not v: continue
    v=v.group(); d=D[Q(r[0]).group()]
    if p=='P31':
        for k in K.get(v,[]):
            if k not in d.setdefault('kind',[]): d['kind'].append(k)
    d['facts'].setdefault(p,[]).append({'q':int(v[1:])})
    if p!='P31' and v not in D: out.add(v)
for r in rows('val'):
    p=r[1].rsplit('/',1)[1][:-1]; v=r[2]; d=D[Q(r[0]).group()]
    if p=='P625':
        m=re.search(r'POINT\(([-\d.eE]+) ([-\d.eE]+)\)',v,re.I)
        if m: d['at']=[round(float(m[1]),5),round(float(m[2]),5)]
        continue
    m=re.match(r'^"([^"]*)"',v)
    if m: x=m[1]
    else:
        try: x=float(v)
        except:
            if re.match(r'-?\d+-\d\d-\d\d',v): x=v[:11].rstrip('T')
            elif re.fullmatch(r'-?\d{4,}',v): x=v
            else: continue
        else:
            if p in('P571','P569','P570','P576','P1619','P575'): x=v
    d['facts'].setdefault(p,[]).append({'v':x})
best={}
for f in glob.glob('raw/num-*.tsv'):
    p=f[8:-4]
    for l in open(f).read().split('\n')[1:]:
        if not l: continue
        i,v,k=l.split('\t'); i=Q(i).group()
        if i not in D or 'Deprecated' in k: continue
        try: v=float(re.search(r'[-+\d.eE]+',v.strip('"')).group())
        except: continue
        best.setdefault((i,p),[[],[]])[0 if 'Preferred' in k else 1].append(v)
for (i,p),(a,b) in best.items():
    v=sorted(a or b); D[i]['facts'][p]=[{'v':v[len(v)//2]}]
out=sorted(out)
L={}
if os.path.exists('outside.json'): L=json.load(open('outside.json'))
left=[x for x in out if x not in L]
for b in range(0,len(left),2500):
    c=left[b:b+2500]
    for x in c: L[x]={}
    for l in ask('SELECT ?i ?v WHERE { VALUES ?i { '+' '.join('wd:'+x for x in c)+' } ?i rdfs:label ?v FILTER(lang(?v)="ru"||lang(?v)="kk"||lang(?v)="en") }'):
        i,v=l.split('\t'); m=lit.match(v)
        if m: L[Q(i).group()][m[2]]=un(m[1])
json.dump(L,open('outside.json','w'),ensure_ascii=False)
for x in out: D.setdefault(x,{'q':int(x[1:]),'n':0,'label':L.get(x,{}),'desc':{},'names':{},'text':{},'facts':{}})
with open('know.jsonl','w') as f:
    for d in D.values(): f.write(json.dumps(d,ensure_ascii=False)+'\n')
print(len(D),len(out),{l:sum(l in d['text'] for d in D.values()) for l in('ru','kk','en')})
