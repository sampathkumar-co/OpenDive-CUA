import subprocess,time,json,sys
S=sys.argv[1];B=sys.argv[2]
def run(args,inp,n=100):
    t=[];us=[]
    for _ in range(n):
        a=time.perf_counter();r=subprocess.run([B,S+'/ws']+args,input=inp,capture_output=True,text=True);t.append((time.perf_counter()-a)*1e3)
        assert r.returncode==0,r.stderr
        us+=[json.loads(l)['micros'] for l in r.stdout.splitlines() if '"micros"' in l]
    t.sort();us.sort()
    return dict(n=n,wall_ms_p50=round(t[n//2],2),p95=round(t[n*95//100],2),action_us_p50=us and us[len(us)//2],action_us_p95=us and us[len(us)*95//100])
json.dump({"version":1,"steps":[{"type":"read","path":"a.txt"}]*32},open(S+'/p.json','w'))
print('dry',run(['--intent','list'],''))
print('1 trusted',run(['--execute','--trusted-workspace','--intent','read a.txt'],'y\n'))
print('1 isolated',run(['--execute','--isolated','--intent','read a.txt'],'y\n'))
print('32 trusted',run(['--execute','--trusted-workspace','--plan',S+'/p.json'],'y\n'*32))
