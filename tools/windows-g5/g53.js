// Local PCM endpoint only. Never connect to a device, model, or action executor.
const {Speech}=require('./opensky/speech');
const input=require('node:readline').createInterface({input:process.stdin});
let speech, event, frame=0;
input.on('line', line=>{
  event={};
  if(line==='reset'){
    frame=0;
    speech=new Speech(()=>{event.start=true;},audio=>{event.audio=audio;},null,16000);
    speech.pauseBlocks=13; // Same final-only local endpoint as G5.2
  }else{
    const pcm=Buffer.from(line,'base64');
    if(!speech || pcm.length!==640 || ++frame>300) throw Error('invalid frame');
    speech.push(pcm);
  }
  process.stdout.write(JSON.stringify(event)+'\n');
});
