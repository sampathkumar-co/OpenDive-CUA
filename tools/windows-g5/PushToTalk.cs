using System;
using System.Drawing;
using System.Globalization;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Text;
using System.Threading;
using System.Windows.Forms;

// Opt-in half-duplex candidate. No microphone on startup or during synthesis.
// One read-only request per broker session; the broker retains console approval.
internal sealed class PushToTalk : Form {
    readonly Button listen = new Button();
    readonly Button stop = new Button();
    readonly Label status = new Label();
    readonly System.Windows.Forms.Timer deadline = new System.Windows.Forms.Timer();
    readonly SpeechSynthesizer synth = new SpeechSynthesizer();
    bool delivered, ended;
    int captureEpoch;

    static bool IsStop(string text) {
        if(text==null) return false;
        string t=text.Trim().ToLowerInvariant();
        return t=="stop" || t=="stop now" || t=="stop opendive" || t=="cancel task";
    }
    static bool ValidText(string text) {
        if(String.IsNullOrWhiteSpace(text) || text.Length>120) return false;
        foreach(char c in text) if(c<32 || c>126) return false;
        return true;
    }
    static void Emit(string line) { Console.WriteLine(line); Console.Out.Flush(); }
    PushToTalk() {
        Text="OpenDive | Local voice";
        ClientSize=new Size(440,175);
        FormBorderStyle=FormBorderStyle.FixedDialog;
        MaximizeBox=false;
        status.SetBounds(14,12,410,76);
        status.Text="Microphone off. Click Listen and speak one request. Review the exact action in the console.";
        listen.SetBounds(14,100,260,48); listen.Text="Listen (one request)";
        stop.SetBounds(286,100,138,48); stop.Text="Stop task";
        Controls.AddRange(new Control[]{status,listen,stop});
        listen.Click+=delegate { Capture(); };
        stop.Click+=delegate { End(); };
        FormClosing+=delegate { SignalStop(); };
        synth.SetOutputToDefaultAudioDevice();
        synth.SpeakCompleted+=delegate(object sender, SpeakCompletedEventArgs e) {
            Post(delegate {
                if(ended) return;
                if(e.Error!=null || e.Cancelled) { End(); return; }
                status.Text="Microphone off. Use Stop task to cancel immediately, or click Listen for stop.";
                listen.Text="Listen for stop"; listen.Enabled=true;
            });
        };
        deadline.Interval=120000; deadline.Tick+=delegate { End(); }; deadline.Start();
    }
    void Post(Action fn) {
        try { BeginInvoke(fn); } catch(InvalidOperationException) { }
    }
    void SignalStop() {
        if(ended) return;
        ended=true; captureEpoch++; deadline.Stop();
        // Emit before cleanup so cancellation does not wait on audio shutdown.
        Emit("STOP");
        synth.SpeakAsyncCancelAll();
    }
    void End() { SignalStop(); Close(); }
    void Capture() {
        if(ended || !listen.Enabled) return;
        listen.Enabled=false;
        status.Text="Microphone requested for one utterance. Stop task cancels immediately.";
        int epoch=++captureEpoch;
        var worker=new Thread(delegate() {
            string text=null; string error=null;
            try {
                // The recognizer is owned by this turn only. Its input is
                // detached and disposed before the UI can initiate playback.
                using(var engine=new SpeechRecognitionEngine(new CultureInfo("en-US"))) {
                    engine.LoadGrammar(new DictationGrammar());
                    engine.InitialSilenceTimeout=TimeSpan.FromSeconds(5);
                    engine.BabbleTimeout=TimeSpan.FromSeconds(4);
                    engine.EndSilenceTimeout=TimeSpan.FromMilliseconds(250);
                    engine.EndSilenceTimeoutAmbiguous=TimeSpan.FromMilliseconds(450);
                    engine.SetInputToDefaultAudioDevice();
                    try {
                        var result=engine.Recognize(TimeSpan.FromSeconds(5));
                        if(result!=null && result.Confidence>=0.65f) text=result.Text;
                    } finally { engine.SetInputToNull(); }
                }
            } catch(Exception ex) { error=ex.GetType().Name; }
            Post(delegate { Complete(epoch,text,error); });
        });
        worker.IsBackground=true; worker.Start();
    }
    void Complete(int epoch,string text,string error) {
        if(ended || epoch!=captureEpoch) return;
        if(error!=null) { status.Text="Microphone off. Recognition unavailable: "+error; End(); return; }
        if(!ValidText(text)) {
            status.Text="Microphone off. No confident command recognized. Try again or stop.";
            listen.Enabled=true; return;
        }
        if(IsStop(text)) { End(); return; }
        if(delivered) {
            status.Text="Microphone off. No stop recognized. Click Stop task for immediate cancellation.";
            listen.Enabled=true; return;
        }
        delivered=true;
        Emit("TEXT "+text);
        status.Text="Microphone off. Request submitted for review; voice never approves actions.";
        // Keep Listen disabled until synthesis has completed.
        try { synth.SpeakAsync("Review the request in the console."); }
        catch(Exception) { End(); }
    }
    protected override void Dispose(bool disposing) {
        if(disposing) { deadline.Dispose(); synth.Dispose(); }
        base.Dispose(disposing);
    }
    [STAThread]
    static int Main(string[] args) {
        Console.OutputEncoding=new UTF8Encoding(false);
        if(args.Length!=1) return 2;
        if(args[0]=="--self-test") {
            if(!IsStop("Stop now") || IsStop("do not stop") || IsStop("say stop") ||
               !ValidText("read file report dot txt") || ValidText("read\nx") ||
               ValidText(new string('a',121)) || ValidText(null)) return 1;
            Console.WriteLine("PTT_SELF_TEST passed=7 scope=protocol_predicates_only"); return 0;
        }
        if(args[0]!="--live-local-mic") return 2;
        try {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using(var form=new PushToTalk()) Application.Run(form);
            return 0;
        } catch(Exception ex) { Console.Error.WriteLine(ex.GetType().Name); return 1; }
    }
}
