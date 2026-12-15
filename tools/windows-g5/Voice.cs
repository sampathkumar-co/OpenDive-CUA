using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Speech.AudioFormat;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Threading;

// Local SAPI only. A fixed grammar cannot supply paths, code, approvals or network destinations.
internal static partial class Voice {
    static readonly string[,] Phrases = {
        {"list files","list"}, {"show files","list"}, {"list the files","list"},
        {"show the directory","list"}, {"list directory","list"},
        {"check notes","exists notes.txt"}, {"check the notes file","exists notes.txt"},
        {"read notes","read notes.txt"}, {"read the notes file","read notes.txt"},
        {"stop opendive","STOP"}, {"stop now","STOP"}, {"cancel task","STOP"}
    };
    static string Map(RecognitionResult r) {
        if (r == null) return null;
        for(int i=0;i<Phrases.GetLength(0);i++)
            if(String.Equals(r.Text,Phrases[i,0],StringComparison.OrdinalIgnoreCase)
                && r.Confidence >= (Phrases[i,1]=="STOP" ? 0.40f : 0.65f))
                return Phrases[i,1];
        return null;
    }
    static SpeechRecognitionEngine Recognizer() {
        var engine = new SpeechRecognitionEngine(new CultureInfo("en-US"));
        var choices = new Choices();
        for(int i=0;i<Phrases.GetLength(0);i++) choices.Add(Phrases[i,0]);
        var builder = new GrammarBuilder(choices);
        builder.Culture = new CultureInfo("en-US");
        engine.LoadGrammar(new Grammar(builder));
        engine.EndSilenceTimeout = TimeSpan.FromMilliseconds(180);
        engine.EndSilenceTimeoutAmbiguous = TimeSpan.FromMilliseconds(350);
        return engine;
    }
    static void Emit(string line) { Console.WriteLine(line); Console.Out.Flush(); }
    // One shared callback path for microphone operation and paced stream tests.
    static int Duplex(SpeechRecognitionEngine engine, SpeechSynthesizer synth,
                      Action<string> emit, TimeSpan timeout, Action<SpeechSynthesizer> afterStop) {
        using(var done=new ManualResetEvent(false)) {
            int stopped=0, delivered=0;
            var mutex=new object();
            engine.SpeechRecognized += delegate(object sender, SpeechRecognizedEventArgs e) {
                string intent=Map(e.Result);
                if(intent==null) return;
                lock(mutex) {
                    if(stopped!=0) return;
                    if(intent=="STOP") {
                        stopped=1; emit("STOP"); done.Set(); return;
                    }
                    if(delivered!=0) return;
                    delivered=1;
                    emit("INTENT "+intent);
                    synth.SpeakAsync("Request received. Review the approval prompt.");
                }
            };
            engine.RecognizeCompleted += delegate { lock(mutex){ if(stopped==0){stopped=1;emit("STOP");done.Set();} } };
            engine.RecognizeAsync(RecognizeMode.Multiple);
            done.WaitOne(timeout);
            lock(mutex){if(stopped==0){stopped=1;emit("STOP");}}
            synth.SpeakAsyncCancelAll();
            if(afterStop!=null) afterStop(synth);
            engine.RecognizeAsyncCancel();
        }
        return 0;
    }
    static int Live() {
        using(var engine=Recognizer())
        using(var synth=new SpeechSynthesizer()) {
            engine.SetInputToDefaultAudioDevice(); // only explicit --live-local-mic
            synth.SetOutputToDefaultAudioDevice();
            return Duplex(engine,synth,Emit,TimeSpan.FromSeconds(120),null);
        }
    }
    static int Bench() {
        int trial=0, success=0;
        using(var engine=Recognizer())
        using(var synth=new SpeechSynthesizer()) {
            var voices=new List<string>();
            foreach(var voice in synth.GetInstalledVoices())
                if(voice.Enabled && voice.VoiceInfo.Culture.Name=="en-US") voices.Add(voice.VoiceInfo.Name);
            if(voices.Count==0) throw new Exception("No local en-US voice");
            for(int k=0;k<10;k++) {
                synth.SelectVoice(voices[k%voices.Count]);
                synth.Rate=(k/voices.Count)%5-2;
                for(int i=0;i<Phrases.GetLength(0);i++) {
                    using(var wave=new MemoryStream()) {
                        synth.SetOutputToWaveStream(wave);
                        synth.Speak(Phrases[i,0]); synth.SetOutputToNull(); wave.Position=0;
                        engine.SetInputToWaveStream(wave);
                        var sw=Stopwatch.StartNew(); var result=engine.Recognize(TimeSpan.FromSeconds(5)); sw.Stop();
                        string mapped=Map(result); bool pass=mapped==Phrases[i,1]; trial++; if(pass) success++;
                        Console.WriteLine("SYNTH_TRIAL "+trial+" expected="+Phrases[i,1]+" actual="+(mapped??"REJECT")+" confidence="+(result==null?"0":result.Confidence.ToString("F4",CultureInfo.InvariantCulture))+" decode_ms="+sw.Elapsed.TotalMilliseconds.ToString("F3",CultureInfo.InvariantCulture)+" pass="+(pass?1:0));
                        engine.SetInputToNull();
                    }
                }
            }
        }
        Console.WriteLine("SYNTH_SUMMARY trials="+trial+" passed="+success+" scope=generated_audio_only");
        return 0;
    }
    static int Main(string[] args) {
        try {
            if(args.Length!=1) return 2;
            if(args[0]=="--live-local-mic") return Live();
            if(args[0]=="--synthetic-bench") return Bench();
            if(args[0]=="--paced-bench") return PacedBench(12);
            if(args[0]=="--paced-probe") return PacedBench(4);
            if(args[0]=="--paced-fast-endpoint") return PacedBench(12,true);
            return 2;
        } catch(Exception e) {Console.Error.WriteLine(e.GetType().Name+": "+e.Message);return 1;}
    }
}
