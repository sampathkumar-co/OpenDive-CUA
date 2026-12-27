using System;
using System.Windows.Forms;
using System.Runtime.InteropServices;

class ProviderProbe : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
    [DllImport("user32.dll", CharSet=CharSet.Ansi, ExactSpelling=true)]
    static extern IntPtr CreateWindowExA(int ex, string cls, string text, int style,
        int x,int y,int width,int height,IntPtr parent,IntPtr id,IntPtr instance,IntPtr param);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern IntPtr CreateWindowExW(int ex, string cls, string text, int style,
        int x,int y,int width,int height,IntPtr parent,IntPtr id,IntPtr instance,IntPtr param);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessage(IntPtr hwnd,int msg,IntPtr w,string text);

    [STAThread]
    static void Main(string[] v) {
        var f = new ProviderProbe {Text=v[0], Width=620, Height=280};
        int k=int.Parse(v[1]), x=int.Parse(v[4]);
        f.Controls.Add(new Button {Text=v[2], Left=x, Top=8, Width=200});
        if(k<2) {
            var c = k==0 ? (Control)new TabControl() : new ListBox();
            c.SetBounds(x,50,530,130);
            c.Name="C"+v[5];
            foreach(var s in new string[]{"Start",v[2],v[3]}) {
                if(k==0) ((TabControl)c).TabPages.Add(s);
                else ((ListBox)c).Items.Add(s);
            }
            if(k==1) ((ListBox)c).SelectedIndex=0;
            f.Controls.Add(c);
            // Optional test-only mutation barrier. No timer or file access
            // in the original fixtures. Request is a private test path.
            if(v.Length==9){
                var timer=new Timer {Interval=25};
                timer.Tick += delegate {
                    if(!System.IO.File.Exists(v[7]))return;
                    timer.Stop();
                    if(v[8]=="reorder"){
                        if(k==0){
                            var tabs=(TabControl)c;
                            var a=tabs.TabPages[1];
                            tabs.TabPages.Remove(a);tabs.TabPages.Add(a);
                            tabs.SelectedIndex=0;
                        }else{
                            var list=(ListBox)c;
                            var a=list.Items[1];list.Items.RemoveAt(1);list.Items.Add(a);
                            list.SelectedIndex=0;
                        }
                    }else if(v[8]=="replace"){
                        Control fresh=k==0?(Control)new TabControl():new ListBox();
                        fresh.Bounds=c.Bounds;fresh.Name=c.Name;
                        foreach(var s in new string[]{"Start",v[2],v[3]}){
                            if(k==0)((TabControl)fresh).TabPages.Add(s);
                            else ((ListBox)fresh).Items.Add(s);
                        }
                        if(k==1)((ListBox)fresh).SelectedIndex=0;
                        f.Controls.Add(fresh);
                        // Force a distinct HWND while the original still exists.
                        if(fresh.Handle==c.Handle)throw new Exception("replacement identity collision");
                        f.Controls.Remove(c);c.Dispose();
                    }else throw new Exception("unknown fixture mutation");
                    System.IO.File.WriteAllText(v[7]+".ack","done");
                };
                timer.Start();
            }
        } else if(v[6]=="forms") {
            for(int i=0;i<2;i++) {
                Control c = k==2 ? (Control)new TextBox {Text="initial"} :
                    new ComboBox {DropDownStyle=ComboBoxStyle.DropDownList, Items={"First"}};
                c.AccessibleName=v[2+i];
                c.Name="C"+v[5]+i;
                c.SetBounds(x,50+75*i,240,24);
                f.Controls.Add(c);
            }
        } else {
            f.Load += delegate {
                for(int i=0;i<2;i++) {
                    int y=45+75*i;
                    var id = new IntPtr(int.Parse(v[5])+i);
                    var zero = IntPtr.Zero;
                    CreateWindowExW(0,"STATIC",v[2+i],0x50000000,x,y,220,20,f.Handle,zero,zero,zero);
                    string cls=k==2?"EDIT":"COMBOBOX", initial=k==2?"initial":"";
                    int style=k==2?0x50810080:0x50010003;
                    var h=v[6]=="ansi"
                        ?CreateWindowExA(0,cls,initial,style,x,y+22,240,k==2?24:100,f.Handle,id,zero,zero)
                        :CreateWindowExW(0,cls,initial,style,x,y+22,240,k==2?24:100,f.Handle,id,zero,zero);
                    if(h==zero) throw new Exception("control creation failed");
                    if(k==3) SendMessage(h,0x143,zero,"First");
                }
            };
        }
        Application.Run(f);
    }
}