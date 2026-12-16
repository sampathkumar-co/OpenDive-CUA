// Local replay only. No action, approval or device interfaces.
const {Speech} = require("./opensky/speech");
const {performance} = require("node:perf_hooks");
const {setTimeout: sleep} = require("node:timers/promises");
const assert = require("node:assert/strict");

async function trial(pcm, early, paced, decode) {
  assert.equal(pcm.length, 64000);
  const starts=[], submissions=[], calls=[], jobs=[], results=[];
  let end=0, maxDrift=0;
  const clock=performance.now();
  function recognize(audio,signal) {
    const call={end, aborted:false};
    calls.push(call);
    signal.addEventListener("abort",()=>{call.aborted=true;},{once:true});
    // Inference may already be running. Always drain the reply and discard stale text.
    const work=decode(audio).then(text=>{
      call.done=performance.now()-clock;
      signal.throwIfAborted();
      return text;
    });
    jobs.push(work.catch(error=>{if(!signal.aborted) throw error;}));
    return work;
  }
  const speech=new Speech(()=>starts.push(end),(audio,pending)=>{
    const index=submissions.length;
    submissions.push(end);
    const submitted=performance.now();
    const signal=new AbortController().signal;
    const text=early?speech.transcript(audio,signal,pending):recognize(audio,signal);
    jobs.push(text.then(value=>{
      results[index]={text:value, wait:performance.now()-submitted, ready:performance.now()-clock};
    }));
  },null,16000);
  // Keep identical endpoint settings in both arms.
  speech.useLocalTranscription(recognize);
  if(!early) speech.recognize=null;
  for(let i=0;i<pcm.length;i+=640){
    end+=320;
    if(paced){
      const target=clock+end/16;
      while(performance.now()<target) await sleep(Math.max(1,target-performance.now()));
      maxDrift=Math.max(maxDrift,performance.now()-target);
    }
    speech.push(pcm.subarray(i,i+640));
  }
  speech.reset();
  for(const job of jobs) await job;
  assert.equal(results.length, submissions.length);
  return {starts,submissions,results,calls,maxDrift};
}

async function serve(){
  const pending=new Map();
  let serial=0, busy=false;
  const write=x=>process.stdout.write(JSON.stringify(x)+"\n");
  const decode=audio=>new Promise(resolve=>{
    const id=++serial; pending.set(id,resolve); write({id,audio});
  });
  require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
    const req=JSON.parse(line);
    if(req.id){
      const done=pending.get(req.id); assert(done); pending.delete(req.id); done(req.text);
    }else{
      assert(!busy); busy=true;
      trial(Buffer.from(req.pcm,'base64'),req.early,req.paced,decode).then(result=>{
        assert.equal(pending.size,0); busy=false; write({result});
      }).catch(e=>{console.error(e);process.exit(1);});
    }
  });
}
if(require.main===module) serve();
module.exports={trial};
