// No device access, transcription provider or action executor.
// A Speech.start event is only a possible interruption.
const { Speech } = require("./speech");
const assert = require("node:assert/strict");
const rate = 16000, block = rate / 50;
function replay(buf) {
  const starts = [], submissions = [], prepares = [], aborts = [];
  let end = 0;
  const speech = new Speech(() => starts.push(end), () => submissions.push(end), null, rate);
  speech.useLocalTranscription(async (_, signal) => {
    prepares.push(end);
    signal.addEventListener("abort", () => aborts.push(end), {once: true});
    return null;
  });
  if (buf.length % (2 * block)) throw Error("incomplete PCM");
  for (let i = 0; i < buf.length; i += 2 * block) {
    end += block;
    speech.push(buf.subarray(i, i + 2 * block));
  }
  speech.reset();
  return {starts, submissions, prepares, aborts};
}
if (process.argv[2] === "test") {
  const hot = Buffer.alloc(block * 2, 7), quiet = Buffer.alloc(block * 2);
  const repeat = (frame,n) => Array(n).fill(frame);
  assert.deepEqual(replay(Buffer.concat(repeat(hot,3))).starts, []);
  const result = replay(Buffer.concat([...repeat(hot,4), ...repeat(quiet,6),
    hot, ...repeat(quiet,13)]));
  assert.deepEqual(result, {starts:[4*block], prepares:[10*block,17*block],
    aborts:[11*block], submissions:[24*block]});
  assert.throws(() => replay(Buffer.alloc(1)));
  console.log("OpenSky speech timing and interrupted prefetch verified");
} else {
  const stream = require("node:readline").createInterface({input:process.stdin});
  stream.on("line", line => {
    const pcm = Buffer.from(line,"base64");
    assert.equal(pcm.length, 2*rate*2);
    console.log(JSON.stringify(replay(pcm)));
  });
}
