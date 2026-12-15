using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Speech.AudioFormat;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Threading;

// In-memory PCM at real-time rate. No physical audio devices are opened.
internal static partial class Voice {
    static readonly SpeechAudioFormatInfo PcmFormat = new SpeechAudioFormatInfo(16000,AudioBitsPerSample.Sixteen,AudioChannel.Mono);
    const int ByteRate=32000;
    static double Now() {return Stopwatch.GetTimestamp()*1000.0/Stopwatch.Frequency;}
    static string F(double value) {return value.ToString("F3",CultureInfo.InvariantCulture);}
    static void Until(double target) {
        while(true) { double remain=target-Now(); if(remain<=0) return; Thread.Sleep((int)Math.Max(1,Math.Min(10,remain))); }
    }
    // Generate PCM and strip only the tail beyond the last sample above an explicit threshold.
    static byte[] Utterance(SpeechSynthesizer source,string phrase) {
        using(var ms=new MemoryStream()) {
            source.SetOutputToAudioStream(ms,PcmFormat);source.Speak(phrase);source.SetOutputToNull();
            byte[] pcm=ms.ToArray();int end=pcm.Length;
            while(end>=2 && Math.Abs((int)BitConverter.ToInt16(pcm,end-2))<=240) end-=2;
            end=Math.Min(pcm.Length,end+2*160); // include 10 ms after last above-threshold sample
            if(end<3200) throw new Exception("Invalid generated audio");
            Array.Resize(ref pcm,end);return pcm;
        }
    }
    abstract class BaseStream:Stream {
        public override bool CanSeek {get{return false;}}
        public override long Length {get{throw new NotSupportedException();}}
        public override long Position {get{throw new NotSupportedException();}set{throw new NotSupportedException();}}
        public override long Seek(long o,SeekOrigin s){throw new NotSupportedException();}
        public override void SetLength(long l){throw new NotSupportedException();}
        public override void Flush(){}
    }
    sealed class Input:BaseStream {
        readonly byte[] data;int pos;double start;
        public double FirstEnd=double.NaN,StopEnd=double.NaN;public int ReadCalls;public int MaxRead;readonly int first,stop;
        public Input(byte[] a,byte[] b,int gapMs) {
            first=a.Length;stop=first+gapMs*32+b.Length;
            data=new byte[stop+ByteRate*2];
            Buffer.BlockCopy(a,0,data,0,a.Length);Buffer.BlockCopy(b,0,data,first+gapMs*32,b.Length);
        }
        public override bool CanRead{get{return true;}} public override bool CanWrite{get{return false;}}
        public override long Length {get{return data.Length;}}
        public override bool CanSeek {get{return true;}}
        public override long Position {get{return pos;}set{if(value<0||value>data.Length)throw new ArgumentOutOfRangeException();pos=(int)value;}}
        public override long Seek(long offset,SeekOrigin origin){Position=(origin==SeekOrigin.Begin?0:origin==SeekOrigin.Current?pos:data.Length)+offset;return pos;}
        public override int Read(byte[] buffer,int offset,int count){
            ReadCalls++;MaxRead=Math.Max(MaxRead,count);if(pos==data.Length)return 0;
            if(start==0)start=Now();
            int n=Math.Min(count,data.Length-pos);
            Until(start+(pos+n)*1000.0/ByteRate);
            Buffer.BlockCopy(data,pos,buffer,offset,n);pos+=n;
            if(double.IsNaN(FirstEnd)&&pos>=first)FirstEnd=start+first*1000.0/ByteRate;
            if(double.IsNaN(StopEnd)&&pos>=stop)StopEnd=start+stop*1000.0/ByteRate;
            return n;
        }
        public override void Write(byte[] b,int o,int c){throw new NotSupportedException();}
    }
    sealed class Output:BaseStream {
        readonly object gate=new object();double start=double.NaN,last=double.NaN;int bytes;
        public double First {get{lock(gate)return start;}}
        public double Last {get{lock(gate)return last;}}
        public override bool CanRead{get{return false;}}public override bool CanWrite{get{return true;}}
        public override long Length {get{lock(gate)return bytes;}}
        public override long Position {get{return Length;}set{if(value!=Length)throw new NotSupportedException();}}
        public override int Read(byte[] b,int o,int c){throw new NotSupportedException();}
        public override void Write(byte[] b,int o,int c){
            if(c==0)return;
            double target;
            lock(gate){if(double.IsNaN(start))start=Now();bytes+=c;target=start+bytes*1000.0/ByteRate;}
            Until(target);
            lock(gate)last=Now();
        }
    }
    static int PacedBench(int trials,bool fastEndpoint=false){
        var rows=new string[,]{{"list files","list","stop now"},{"check notes","exists notes.txt","cancel task"},{"read notes","read notes.txt","stop opendive"},{"show files","list","stop now"}};
        int passed=0;
        using(var source=new SpeechSynthesizer()){
            var voices=new System.Collections.Generic.List<string>();
            foreach(var voice in source.GetInstalledVoices())if(voice.Enabled&&voice.VoiceInfo.Culture.Name=="en-US")voices.Add(voice.VoiceInfo.Name);
            if(voices.Count==0)throw new Exception("No local voice");
            for(int i=0;i<trials;i++){
                int j=i%4;
                source.SelectVoice(voices[(i/4)%voices.Count]);source.Rate=(i/4)-1;
                byte[] a=Utterance(source,rows[j,0]),b=Utterance(source,rows[j,2]);
                using(var input=new Input(a,b,600))
                using(var output=new Output())
                using(var recognizer=Recognizer())
                using(var synth=new SpeechSynthesizer())
                using(var completed=new ManualResetEvent(false)){
                    string intent=null;double stopEvent=double.NaN,outputComplete=double.NaN;bool cancelled=false;
                    int count=0,after=0;bool heardStop=false;string recognitionError="none";double hypothesis=double.NaN,secondDetection=double.NaN;float hypothesisConfidence=0;int detected=0;
                    if(fastEndpoint){
                        recognizer.EndSilenceTimeout=TimeSpan.FromMilliseconds(50);
                        recognizer.EndSilenceTimeoutAmbiguous=TimeSpan.FromMilliseconds(80);
                        recognizer.UpdateRecognizerSetting("ResponseSpeed",40);
                        recognizer.UpdateRecognizerSetting("ComplexResponseSpeed",80);
                    }
                    recognizer.SetInputToAudioStream(input,PcmFormat);
                    recognizer.SpeechDetected+=delegate {detected++;if(detected==2)secondDetection=Now();};
                    recognizer.SpeechHypothesized+=delegate(object sender,SpeechHypothesizedEventArgs e){
                        if(double.IsNaN(hypothesis)&&Map(e.Result)=="STOP"){hypothesis=Now();hypothesisConfidence=e.Result.Confidence;}
                    };
                    recognizer.SpeechRecognized+=delegate(object sender,SpeechRecognizedEventArgs e){if(Map(e.Result)=="STOP")heardStop=true;};
                    recognizer.RecognizeCompleted+=delegate(object sender,RecognizeCompletedEventArgs e){if(e.Error!=null)recognitionError=e.Error.GetType().Name;};
                    synth.SetOutputToAudioStream(output,PcmFormat);
                    synth.SpeakCompleted+=delegate(object sender,SpeakCompletedEventArgs e){cancelled=e.Cancelled;outputComplete=Now();completed.Set();};
                    Duplex(recognizer,synth,delegate(string evt){
                        if(evt=="STOP"){stopEvent=Now();}
                        else{if(!double.IsNaN(stopEvent))after++;count++;intent=evt.Substring(7);}
                    },TimeSpan.FromSeconds(10),delegate(SpeechSynthesizer x){completed.WaitOne(TimeSpan.FromSeconds(4));});
                    double response=output.First-input.FirstEnd;
                    double interruption=stopEvent-input.StopEnd;
                    double quiet=outputComplete-input.StopEnd;
                    bool overlap=!double.IsNaN(output.First)&&output.First<input.StopEnd&&outputComplete>input.StopEnd;
                    bool pass=intent==rows[j,1]&&count==1&&after==0&&heardStop&&cancelled&&overlap&&!double.IsNaN(interruption)&&response>=0&&response<=800&&interruption>=-20&&quiet<=250;
                    if(pass)passed++;
                    Console.WriteLine("PACED_TRIAL "+(i+1)+" intent="+(intent??"NONE")+" expected="+rows[j,1]+" response_ms="+F(response)+" stop_event_ms="+F(interruption)+" output_quiet_ms="+F(quiet)+" output_cancelled="+(cancelled?1:0)+" overlap="+(overlap?1:0)+" stop_hypothesis_ms="+F(hypothesis-input.StopEnd)+" hypothesis_confidence="+hypothesisConfidence.ToString("F3",CultureInfo.InvariantCulture)+" second_detection_ms="+F(secondDetection-input.StopEnd)+" detected="+detected+" heard_stop="+(heardStop?1:0)+" recognizer_error="+recognitionError+" read_calls="+input.ReadCalls+" max_read="+input.MaxRead+" after_stop_events="+after+" pass="+(pass?1:0));Console.Out.Flush();
                }
            }
            Console.WriteLine("PACED_SUMMARY trials="+trials+" passed="+passed+" fast_endpoint="+(fastEndpoint?1:0)+" scope=paced_pcm_streams_no_physical_endpoints");
        }
        return passed==trials?0:3;
    }
}
