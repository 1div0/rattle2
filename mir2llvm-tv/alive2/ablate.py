"""Drops one kind of inferred annotation at a time from what `opt` wrote, for each function that bench.py saw refuted: ablate.py ALIVE BENCH_OUT SCRATCH"""
import os,json,re,subprocess,sys
from concurrent.futures import ThreadPoolExecutor
A=sys.argv[1]
S={'none':[],'tail':[(r'\btail call','call')],'initializes':[(r'initializes\(\((?:[^()]|\([^()]*\))*\)\) ?','')],
'nofree':[(r'\bnofree\b','')],'captures':[(r'captures\([^)]*\) ?','')],'noreturn':[(r'\bnoreturn\b','')],'mem':[(r'\b(readnone|readonly|writeonly)\b',''),(r'memory\([^)]*\)','')]}
S['params']=S['nofree']+S['captures']+S['mem']+S['initializes']
S['all']=S['params']+S['tail']+S['noreturn']
rows=[r for r in json.load(open(f'{sys.argv[2]}/rows.json')) if r['verdict']=='incorrect']
def go(j):
    r,k=j; m=r['module']; t=open(f'{sys.argv[2]}/{m}.O3.ll').read()
    for a,b in S[k]: t=re.sub(a,b,t)
    p=f'{sys.argv[3]}/{m}.{k}.ll'; os.path.exists(p) or open(p,'w').write(t)
    q=subprocess.run(['timeout','30',A,'--smt-to=25000','--func='+r['name'],f'{sys.argv[2]}/{m}.pre.ll',p],capture_output=True,text=True)
    o=q.stdout+q.stderr
    return 'ok' if '1 correct' in o else (re.findall(r'ERROR: (.*)',o) or ['timeout'])[0][:34]
jobs=[(r,k) for r in rows for k in S]
import os; os.makedirs(sys.argv[3],exist_ok=True)
for k in S:
  for m in {r['module'] for r in rows}: go(({'module':m,'name':'zz'},k))
with ThreadPoolExecutor(20) as p: res=list(p.map(go,jobs))
i=0
for r in rows:
    print(r['module'],r['name'],{k:res[i+n] for n,k in enumerate(S)}); i+=len(S)
