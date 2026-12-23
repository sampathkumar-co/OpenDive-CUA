"""Disposable Linux CI only: actual kernel destination confinement.
No public network access. The approved peer uses an RFC 5737 documentation
address in a separate namespace; two forbidden peers distinguish IP and port.
"""
import argparse,http.server,json,os,pathlib,socket,subprocess,sys,tempfile,threading

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("--user",required=True);p.add_argument("--python",required=True);p.add_argument("--binary",required=True);a=p.parse_args()
assert os.geteuid()==0 and os.environ.get("GITHUB_ACTIONS")=="true"
assert os.readlink("/proc/self/ns/net")!=os.readlink("/proc/1/ns/net")
def cmd(*argv,**kwargs):return subprocess.run(argv,check=True,text=True,**kwargs)
assert not subprocess.check_output(["ip","route","show","default"]).strip()
assert not subprocess.check_output(["ip","-6","route","show","default"]).strip()
assert [x["ifname"] for x in json.loads(subprocess.check_output(["ip","-j","link"]))]==["lo"]
cmd("ip","addr","add","192.0.2.1/32","dev","lo")
cmd("ip","addr","add","192.0.2.2/32","dev","lo")
counts={"approved":0,"other_ip":0,"other_port":0}
def server(ip,port,key):
    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            counts[key]+=1
            body=b'<title>Network fixture</title><p id="result">Ready</p><input name="editor"><button type="button" id="apply" onclick="document.getElementById(\'result\').textContent=document.querySelector(\'[name=editor]\').value">Apply</button>' if key=="approved" else b"forbidden"
            self.send_response(200);self.send_header("Content-Type","text/html");self.send_header("Content-Length",str(len(body)));self.end_headers();self.wfile.write(body)
        def log_message(self,*_):pass
    s=http.server.ThreadingHTTPServer((ip,port),H);threading.Thread(target=s.serve_forever,daemon=True).start();return s
allowed=server("192.0.2.1",0,"approved");port=allowed.server_port
otherip=server("192.0.2.2",port,"other_ip")
otherport=server("192.0.2.1",0,"other_port")
targets=[("192.0.2.1",port),("192.0.2.2",port),("192.0.2.1",otherport.server_port)]
def probe(ip,p,expected):
    src="import socket,sys\ntry:\n s=socket.create_connection((sys.argv[1],int(sys.argv[2])),timeout=1);s.sendall(b'GET / HTTP/1.0\\r\\n\\r\\n');assert s.recv(32).startswith(b'HTTP/');s.close();print('connected')\nexcept OSError:print('denied')"
    result=cmd("runuser","-u",a.user,"--",a.python,"-I","-c",src,ip,str(p),capture_output=True).stdout.strip()
    assert result==expected,(ip,p,result,expected)
    print("G3_KERNEL_PROBE",json.dumps({"ip":ip,"port":p,"result":result}),flush=True)
try:
    for ip,p in targets:probe(ip,p,"connected")
    assert all(v==1 for v in counts.values()),counts
    rules=f"""table inet od_g3 {{
      chain output {{
        type filter hook output priority 0; policy drop;
        ct state established,related accept
        ip daddr 192.0.2.1 tcp dport {port} ct state new counter accept
        counter drop
      }}
    }}"""
    cmd("nft","-f","-",input=rules)
    for (ip,p),expect in zip(targets,["connected","denied","denied"]):probe(ip,p,expect)
    base=f"http://192.0.2.1:{port}"
    with tempfile.TemporaryDirectory() as td:
        os.chmod(td,0o755)
        plan=pathlib.Path(td)/"plan.json"
        plan.write_text(json.dumps({"version":1,"steps":[{"type":"navigate","url":base+"/","expected_title":"Network fixture"},{"type":"fill","id":"name:editor","value":"verified"},{"type":"activate","id":"dom_id:apply","verify_id":"dom_id:result","expected":"verified"},{"type":"read","id":"dom_id:result","expected":"verified"}]}))
        os.chmod(plan,0o644)
        result=cmd("runuser","-u",a.user,"--",a.binary,"browser","--origin",base,"--python",a.python,"--transport","local_http","--trusted-network-fixture","--execute","--plan",str(plan),input="y\n"*4,capture_output=True,timeout=45)
        print(result.stdout,flush=True)
        events=[v for l in result.stdout.splitlines() if (v:=json.loads(l)).get("route")=="browser"]
        assert len(events)==4 and all(v["ok"] for v in events)
    assert counts["approved"]>=3 and counts["other_ip"]==counts["other_port"]==1,counts
    print(cmd("nft","list","table","inet","od_g3",capture_output=True).stdout)
    print("G3_KERNEL_ORIGIN_RESULT",json.dumps({"verified_actions":4,"forbidden_ip_deliveries_after_guard":0,"forbidden_port_deliveries_after_guard":0,"before_guard_positive_controls":3,"scope":"non-public documentation addresses; no default route; kernel exact IPv4 TCP destination guard"}),flush=True)
finally:
    for s in [allowed,otherip,otherport]:s.shutdown();s.server_close()
