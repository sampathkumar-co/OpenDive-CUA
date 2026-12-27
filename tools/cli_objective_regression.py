"""Drive the installed command line the way a person would: plain y/N answers, scripted planner."""
import json,os,shutil,subprocess,sys,threading,uuid
sys.path.insert(0,str(__import__("pathlib").Path(__file__).parent));import evaluation_runner as R
from http.server import *
from pathlib import Path
B=str(Path(sys.argv[1]).resolve())
acc=lambda *r:{"requirements_by_word":[{"kind":k,"destination":d,"through_word":"end" if t is None else None,**({} if t is None else {"through":t})} for k,t,d in r]}
def fix(v):
    if isinstance(v,dict):return {k:fix(x) for k,x in v.items() if not(k=="through_word" and x is None)}
    return [fix(x) for x in v] if isinstance(v,list) else v
plan=lambda *s:{"kind":"plan","plan":{"version":1,"steps":list(s)}}
cur=None
ROOT=Path('cli-regression-'+uuid.uuid4().hex[:8]).resolve();ROOT.mkdir()
class H(BaseHTTPRequestHandler):
    def log_message(s,*a):pass
    def do_POST(s):
        q=json.loads(json.loads(s.rfile.read(int(s.headers['Content-Length'])))["messages"][-1]["content"]);ph,r=cur.reply(q)
        b=json.dumps({"choices":[{"finish_reason":"stop","message":{"content":json.dumps(cur.materialize(r,q))}}]}).encode()
        s.send_response(200);s.send_header('Content-Length',str(len(b)));s.end_headers();s.wfile.write(b)
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
bad=0
def go(name,intent,script,files,ok,created=(),extra=("--execute",),answers='y\n'*30,text=None):
    global cur,bad;cur=R.SyntheticPlanner({k:[fix(x) for x in v] for k,v in script.items()})
    # Python's own temporary folders admit only their owner on Windows, which the restricted worker is not.
    w=ROOT/str(len(list(ROOT.iterdir())));w.mkdir()
    for k,v in files.items():(w/k).write_text(v)
    env={**os.environ,"OPENDIVE_SUPERVISED_STDIN":"1","OPENDIVE_PLANNING_ENDPOINT":f"http://127.0.0.1:{srv.server_port}/v1/chat/completions","OPENDIVE_MODEL":"m","OPENDIVE_ACCEPTANCE_OUTPUT":"json_schema","OPENDIVE_WORKFLOW_OUTPUT":"json_schema"}
    p=subprocess.run([B,str(w),*extra,"--trusted-workspace","--cloud","--intent",intent],input=answers,capture_output=True,text=True,env=env,timeout=60)
    got=sorted({x.name for x in w.iterdir()}-set(files));res=[json.loads(l) for l in p.stdout.splitlines() if '"objective_result"' in l]
    good=(p.returncode==0)==ok and got==sorted(created) and (text is None or text in p.stdout+p.stderr);bad+=not good
    print("ok " if good else "BAD",name,p.returncode,got,res and res[-1]["status"],p.stderr.count("[y/N]"),p.stderr.strip().splitlines()[-1][:150])
C={"acceptance":[acc(("workspace_delivery",None,"done.txt"))],"workspace":[plan({"type":"create","path":"done.txt","text":"yes"})]}
st=lambda s,**k:{"route":"filesystem","span":s,"source":None,"check_target":None,"check_text":None,"when_stage":None,"when_true":None,**k}
IF={"workflow":[{"kind":"stages","stages":[st("If flag.txt exists,",check_target="flag.txt"),st("create done.txt containing yes",when_stage=1,when_true=True)]}],**C}
go('create','Create done.txt containing yes',C,{'n':'1'},True,['done.txt'])
go('condition false','If flag.txt exists, create done.txt containing yes',IF,{'n':'1'},True)
go('condition true','If flag.txt exists, create done.txt containing yes',IF,{'flag.txt':'1'},True,['done.txt'])
go('condition ignored by plan','If flag.txt exists, create done.txt containing yes',C,{'n':'1'},False)
go('extra step dropped','Create done.txt containing yes and email it to Asha',C,{'n':'1'},False)
go('plan only','Create done.txt containing yes',C,{'n':'1'},True,extra=(),text='"planned"')
go('nothing sent when refused','Create done.txt containing yes',C,{'n':'1'},False,answers='n\n',text='network consent denied')
go('write refused','Create done.txt containing yes',C,{'n':'1'},False,answers='y\nn\n')
shutil.rmtree(ROOT,ignore_errors=True);sys.exit(bad)
