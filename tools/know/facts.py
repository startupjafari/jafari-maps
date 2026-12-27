# названия, статьи, свойства: пачками по 2500 тем
import json,re,time,sys,os,pickle
from concurrent.futures import ThreadPoolExecutor
from q import q
P='PREFIX wikibase: <http://wikiba.se/ontology#> PREFIX schema: <http://schema.org/> PREFIX wdt: <http://www.wikidata.org/prop/direct/> PREFIX wd: <http://www.wikidata.org/entity/> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> PREFIX skos: <http://www.w3.org/2004/02/skos/core#> PREFIX p: <http://www.wikidata.org/prop/> PREFIX psn: <http://www.wikidata.org/prop/statement/value-normalized/> PREFIX psv: <http://www.wikidata.org/prop/statement/value/> '
LINK='P36 P37 P38 P47 P35 P6 P30 P17 P131 P206 P469 P974 P403 P885 P31 P106 P27 P421 P112 P138 P61 P1376 P186 P84 P170 P50 P136 P463 P122 P19 P20 P201 P200 P4552 P706'.split()
VAL='P571 P569 P570 P1082 P625 P297 P474 P576 P1619 P575 P281 P856'.split()
NUM='P2046 P2044 P2043 P4511 P2048 P2049 P2047 P2052 P2660 P4552 P2225 P2583 P2120 P2050'.split()
ids=sorted(json.load(open('items.json')).items(),key=lambda x:-x[1]); ids=[i for i,_ in ids]
N=2500; jobs=[]
os.makedirs('raw',exist_ok=True)
for b in range(0,len(ids),N):
    v='VALUES ?i { '+' '.join('wd:'+i for i in ids[b:b+N])+' } '
    L=' FILTER(lang(?v)="ru"||lang(?v)="kk"||lang(?v)="en")'
    S={'art':'SELECT ?i ?w ?v WHERE { '+v+'VALUES ?w { <https://ru.wikipedia.org/> <https://kk.wikipedia.org/> <https://en.wikipedia.org/> } ?a schema:about ?i ; schema:isPartOf ?w ; schema:name ?v }',
     'label':'SELECT ?i ?v WHERE { '+v+'?i rdfs:label ?v'+L+' }','alias':'SELECT ?i ?v WHERE { '+v+'?i skos:altLabel ?v'+L+' }',
     'desc':'SELECT ?i ?v WHERE { '+v+'?i schema:description ?v'+L+' }',
     'link':'SELECT ?i ?p ?v WHERE { '+v+'VALUES ?p { '+' '.join('wdt:'+p for p in LINK)+' } ?i ?p ?v }',
     'val':'SELECT ?i ?p ?v WHERE { '+v+'VALUES ?p { '+' '.join('wdt:'+p for p in VAL)+' } ?i ?p ?v }'}
    for k,s in S.items(): jobs.append((f'raw/{k}-{b//N}.tsv',s))
for p in NUM:
    jobs.append((f'raw/num-{p}.tsv','SELECT ?i ?v ?r WHERE { ?i p:%s ?s . ?s psn:%s ?q ; wikibase:rank ?r . ?q wikibase:quantityAmount ?v . ?i wikibase:sitelinks ?n . FILTER(?n>=2) }'%(p,p)))
def run(j):
    f,s=j
    if os.path.exists(f): return
    for t in range(6):
        try:
            r=q(P+s,t=120); open(f+'.t','w').write(r); os.rename(f+'.t',f); return
        except Exception as e: err=e; time.sleep(5+10*t)
    print('FAIL',f,err,flush=True)
with ThreadPoolExecutor(3) as ex: list(ex.map(run,jobs))
print('done',len(jobs),flush=True)
