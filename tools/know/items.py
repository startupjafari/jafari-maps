import sys,json,time,re
from concurrent.futures import ThreadPoolExecutor
from q import q
P='''PREFIX wikibase: <http://wikiba.se/ontology#> PREFIX schema: <http://schema.org/> PREFIX wdt: <http://www.wikidata.org/prop/direct/> PREFIX wd: <http://www.wikidata.org/entity/> '''
R='?a schema:about ?i ; schema:isPartOf <https://ru.wikipedia.org/> . '
BAD='Q4167836 Q11266439 Q4167410 Q11753321 Q19887878 Q20010800 Q24046192 Q13406463 Q14204246 Q18340514 Q3186692 Q577 Q29964144 Q15184295 Q4663903 Q20769287 Q56876519 Q21528878 Q11879590 Q12308941 Q202444 Q101352 Q17099416'
sets={
 'bad':f'SELECT DISTINCT ?i WHERE {{ VALUES ?t {{ {" ".join("wd:"+x for x in BAD.split())} }} ?i wdt:P31 ?t ; wikibase:sitelinks ?n . FILTER(?n>=15) }}',
 'top':f'SELECT ?i ?n WHERE {{ ?i wikibase:sitelinks ?n . FILTER(?n>=55) {R} }}',
 'kz':f'SELECT DISTINCT ?i ?n WHERE {{ ?i wdt:P17 wd:Q232 ; wikibase:sitelinks ?n . FILTER(?n>=2) {R} }}',
 'kzpeople':f'SELECT DISTINCT ?i ?n WHERE {{ ?i wdt:P27 wd:Q232 ; wikibase:sitelinks ?n . FILTER(?n>=12) {R} }}',
}
for c in 'Q4022 Q23397 Q8502 Q165 Q8514 Q46169 Q34038 Q150784 Q8072 Q23442 Q35509 Q46831 Q9259 Q570116 Q3957 Q515 Q1549591 Q5119 Q6256 Q3624078 Q47521 Q37901 Q39594 Q40080 Q185113 Q33837 Q35666 Q131681 Q12323 Q12280 Q194195 Q839954 Q4989906 Q33506 Q23413 Q16560 Q44539 Q1248784 Q928830 Q22698 Q188509 Q10864048 Q133056 Q43742 Q12518 Q11303 Q483110 Q43229'.split():
    sets['c'+c]=f'SELECT DISTINCT ?i ?n WHERE {{ ?i wdt:P31 wd:{c} ; wikibase:sitelinks ?n . FILTER(?n>={30 if c in("Q515","Q1549591","Q3957") else 18}) {R} }}'
def run(k):
    for t in range(4):
        try: return k,[l.split('\t') for l in q(P+sets[k]).splitlines()[1:]]
        except Exception as e: err=e; time.sleep(3+4*t)
    print('FAIL',k,err); return k,[]
with ThreadPoolExecutor(2) as ex: got=dict(ex.map(run,sets))
Q=lambda s:re.search(r'Q\d+',s).group()
bad={Q(r[0]) for r in got.pop('bad')}
items={}
for k,rows in got.items():
    for r in rows:
        i=Q(r[0])
        if i not in bad: items[i]=int(re.findall(r'\d+',r[1])[0])
print({k:len(v) for k,v in got.items()},len(bad)); print(len(items))
json.dump(items,open('items.json','w'))
