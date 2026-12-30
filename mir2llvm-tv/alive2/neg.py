"""Whether alive-tv refutes `opt` acting on planted facts: neg.py OUT ALIVE...

`planted` optimizes the bogus module and compares it with the honest one. `bogus-both-sides` starts from the bogus one, so nothing
can refute it: what `mir2llvm` writes wrongly is `mir2llvm-tv`'s to catch."""
import os,subprocess,re,sys
from concurrent.futures import ThreadPoolExecutor
OUT=sys.argv[1]
BUILDS=dict(enumerate(sys.argv[2:]))
os.makedirs(OUT,exist_ok=True)
H='target datalayout = "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128"\ntarget triple = "x86_64-unknown-linux-gnu"\n'
C={}
HEAD='define i1 @f(ARG) nounwind%s {\n %%p = call ptr @NAME(i64 SIZE)\n %%z = icmp eq ptr %%p, null\n br i1 %%z, label %%no, label %%yes\nyes:\n call void @FREE(ptr %%p)\n ret i1 1\nno:\n ret i1 0\n}\n'
NB=' "no-builtin-malloc" "no-builtin-free"'
PLAIN='declare ptr @NAME(i64)\ndeclare void @FREE(ptr)\n'
KIND='declare noalias ptr @NAME(i64) nounwind allockind("alloc,uninitialized") allocsize(0) "alloc-family"="m"\ndeclare void @FREE(ptr allocptr) nounwind allockind("free") "alloc-family"="m"\n'
OURS='declare noalias ptr @NAME(i64) nounwind allocsize(0)\ndeclare void @FREE(ptr) nounwind\n'
def fill(t,n,f,huge): return t.replace('NAME',n).replace('FREE',f).replace('ARG','' if huge else 'i64 %n').replace('SIZE','4611686018427387904' if huge else '%n')
for huge in(0,1):
    x='-huge' if huge else ''
    C['malloc'+x]=(fill(HEAD%NB+PLAIN.replace('i64)','i64)'+NB).replace('(ptr)','(ptr)'+NB),'malloc','free',huge),fill(HEAD%''+PLAIN,'malloc','free',huge))
    C['ours'+x]=(fill(HEAD%NB+OURS,'mir2llvm_allocate','mir2llvm_deallocate',huge),fill(HEAD%NB+KIND,'mir2llvm_allocate','mir2llvm_deallocate',huge))
def pair(name,t,honest,bogus): C[name]=(t.replace('@@',honest),t.replace('@@',bogus))
pair('nuw','define i1 @f(i32 %a) {\n %s = add@@ i32 %a, 1\n %c = icmp ugt i32 %s, %a\n ret i1 %c\n}\n','',' nuw')
pair('nsw','define i1 @f(i32 %a) {\n %s = add@@ i32 %a, 1\n %c = icmp sgt i32 %s, %a\n ret i1 %c\n}\n','',' nsw')
pair('trunc-nuw','define i64 @f(i64 %a) {\n %s = trunc@@ i64 %a to i32\n %c = zext i32 %s to i64\n ret i64 %c\n}\n','',' nuw')
pair('range','define i1 @f(ptr %p) {\n %b = load i8, ptr %p, align 1@@\n %c = icmp ult i8 %b, 2\n ret i1 %c\n}\n!1 = !{i8 0, i8 2}\n','',', !range !1')
pair('nonnull','define i1 @f(ptr %p) {\n %b = load ptr, ptr %p, align 8@@\n %c = icmp eq ptr %b, null\n ret i1 %c\n}\n!0 = !{}\n','',', !nonnull !0')
pair('assume','define i1 @f(i32 %a) {\n %n = icmp ne i32 %a, 0\n @@\n ret i1 %n\n}\ndeclare void @llvm.assume(i1)\n','','call void @llvm.assume(i1 %n)')
pair('noalias','define i32 @f(ptr@@ %p, ptr@@ %q) {\n store i32 1, ptr %p, align 4\n store i32 2, ptr %q, align 4\n %v = load i32, ptr %p, align 4\n ret i32 %v\n}\n','',' noalias')
pair('inbounds','define i1 @f(ptr %p, i64 %i) {\n %j = and i64 %i, 255\n %q = getelementptr@@ i8, ptr %p, i64 %j\n %c = icmp uge ptr %q, %p\n ret i1 %c\n}\n','',' inbounds')
def alive(k,a,b,e=()):
    q=subprocess.run(['timeout','60',BUILDS[k],'--smt-to=55000',*e,a,b],capture_output=True,text=True); o=q.stdout+q.stderr
    return 'validated' if '1 correct' in o else 'REFUTED' if '1 incorrect' in o else (re.findall('ERROR: (.*)',o) or ['timeout'])[0]
def go(n):
    h,b=C[n]; P=f'{OUT}/{n}.'
    for k,t in(('honest',h),('bogus',b)):
        open(P+k+'.ll','w').write(H+t); subprocess.run(['opt','-S','-passes=default<O3>',P+k+'.ll','-o',P+k+'.opt.ll'],check=True)
    r=[n]
    for k in BUILDS:
        r+=[str(k)+': planted='+alive(k,P+'honest.ll',P+'bogus.opt.ll'),'honest='+alive(k,P+'honest.ll',P+'honest.opt.ll'),'bogus-both-sides='+alive(k,P+'bogus.ll',P+'bogus.opt.ll')]
    return ' | '.join(r)
with ThreadPoolExecutor(10) as p:
    for x in p.map(go,C): print(x)
