import re
r=open('${AERO_TMP:?}/ropes.txt').read().split('\n')[:-1]
prev=None; s=0
for i,l in enumerate(r):
    n=float(re.search(r'len ([\d.]+)',l)[1])
    if prev is not None and n>prev: s=i; break
    prev=n
print('начало',s,'из',len(r))
for i in [max(0,s-1)]+list(range(s,min(len(r),s+190),14)): print(r[i][5:][:800])
