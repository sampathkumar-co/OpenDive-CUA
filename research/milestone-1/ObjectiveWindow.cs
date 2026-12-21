using System;
using System.IO;
using System.Text;
using System.Windows.Forms;

static class ObjectiveWindow {
    static string Encode(string value) { return Convert.ToBase64String(Encoding.UTF8.GetBytes(value)); }

    [STAThread]
    static void Main(string[] args) {
        if (args.Length != 5) return;
        var form = new Form { Text=args[0], Width=540, Height=260 };
        var first = new TextBox { Name="FirstField", AccessibleName=args[2], Text="initial" };
        var second = new TextBox { Name="SecondField", AccessibleName=args[3], Text="initial" };
        var toggle = new CheckBox { Name="ReadyFlag", Text="Ready for review", AccessibleName="Ready for review" };
        first.SetBounds(24,24,440,27);
        second.SetBounds(24,76,440,27);
        toggle.SetBounds(24,128,320,28);
        form.Controls.AddRange(new Control[]{first,second,toggle});
        var mode=args[4];
        if (mode=="reveal") second.Hide();
        string snapshot=args[1];
        Action record=delegate {
            File.WriteAllLines(snapshot,new[]{Encode(first.Text),Encode(second.Text),toggle.Checked?"1":"0"});
        };
        first.TextChanged+=delegate{
            if(mode=="reveal") second.Show();
            record();
        };
        second.TextChanged+=delegate{
            if(mode=="reset") first.Text="reset by the application";
            record();
        };
        toggle.CheckedChanged+=delegate{record();};
        form.Shown+=delegate{record();};
        Application.Run(form);
    }
}
