import os
def rep(p,pairs):
    s=open(p).read()
    for a,b in pairs:
        n=s.count(a); assert n==1,(n,a[:80]); s=s.replace(a,b)
    mode=os.stat(p).st_mode   # keep permissions (the execute bit on scripts)
    open(p+'.tmp','w').write(s); os.chmod(p+'.tmp',mode); os.replace(p+'.tmp',p)
