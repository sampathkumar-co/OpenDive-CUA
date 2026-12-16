"""Development-only process resource sampler for actual WebRTC smoke tests."""
import json, threading, time
import psutil

class ResourceSampler:
    def __init__(self,sidecar_pid):
        self.sidecar_pid=sidecar_pid
        self.parent=psutil.Process()
        self.phase='startup'
        self.rows=[]
        self.done=threading.Event()
        self.start=time.monotonic()
        self.previous={}
        self.thread=threading.Thread(target=self.run,daemon=True)
    def set_phase(self,phase):self.phase=phase
    def launch(self):self.thread.start()
    def run(self):
        while not self.done.is_set():
            stamp=time.monotonic()
            try:children=self.parent.children(recursive=True)
            except psutil.Error:children=[]
            sidecar=set()
            try:
                p=psutil.Process(self.sidecar_pid)
                sidecar={p.pid,*[c.pid for c in p.children(recursive=True)]}
            except psutil.Error:pass
            groups={'sidecar':{'rss_bytes':0,'cpu_seconds_delta':0.,'processes':0},
                    'browser_and_driver':{'rss_bytes':0,'cpu_seconds_delta':0.,'processes':0}}
            current={}
            for p in children:
                try:
                    ident=(p.pid,p.create_time());cpu=p.cpu_times();total=cpu.user+cpu.system
                    g=groups['sidecar' if p.pid in sidecar else 'browser_and_driver']
                    g['rss_bytes']+=p.memory_info().rss;g['processes']+=1
                    if ident in self.previous:g['cpu_seconds_delta']+=max(0,total-self.previous[ident])
                    current[ident]=total
                except psutil.Error:continue
            self.previous=current
            self.rows.append(dict(ms=(stamp-self.start)*1000,phase=self.phase,**groups))
            self.done.wait(.1)
    def finish(self,path):
        self.done.set();self.thread.join(timeout=3)
        if self.thread.is_alive():raise RuntimeError('resource sampler did not stop')
        if not self.rows:raise RuntimeError('missing resource samples')
        path.write_text(json.dumps(self.rows,indent=2))
        def group(rows,key):
            return dict(peak_rss_mib=max((r[key]['rss_bytes'] for r in rows),default=0)/1048576,
                observed_cpu_seconds=sum(r[key]['cpu_seconds_delta'] for r in rows),
                peak_processes=max((r[key]['processes'] for r in rows),default=0))
        summary=dict(samples=len(self.rows),interval_ms=100,
            sidecar=group(self.rows,'sidecar'),browser_and_driver=group(self.rows,'browser_and_driver'),
            peak_combined_rss_mib=max(r['sidecar']['rss_bytes']+r['browser_and_driver']['rss_bytes'] for r in self.rows)/1048576,
            phases={phase:{'sidecar':group(rows,'sidecar'),'browser_and_driver':group(rows,'browser_and_driver')}
                for phase in sorted({r['phase'] for r in self.rows}) for rows in [[r for r in self.rows if r['phase']==phase]]})
        return summary
