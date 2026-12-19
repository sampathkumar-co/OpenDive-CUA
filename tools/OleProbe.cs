// Disposable independent OLE source and target. Captures no desktop data.
using System;
using System.Drawing;
using System.Windows.Forms;
class OleProbe {
    [STAThread] static void Main(string[] args) {
        string token = args[0];
        var src = new Form { Text = token + " source", StartPosition = FormStartPosition.Manual,
            Bounds = new Rectangle(48, 128, 300, 230) };
        var dst = new Form { Text = token.Substring(5,6) + " destination", StartPosition = FormStartPosition.Manual,
            Bounds = new Rectangle(408, 128, 300, 230), AllowDrop = true };
        var left = new Label { Text = "Drag synthetic text", AutoSize = true, Location = new Point(15, 15) };
        var right = new Label { Text = "Drop here", AutoSize = true, Location = new Point(15, 15) };
        src.Controls.Add(left); dst.Controls.Add(right);
        bool armed = false;
        src.MouseDown += (s,e) => {armed = e.Button==MouseButtons.Left; Console.WriteLine("down");};
        src.MouseMove += (s,e) => {
            if (!armed || e.Button != MouseButtons.Left) return;
            armed = false;
            var effect = src.DoDragDrop(new DataObject(DataFormats.UnicodeText, token), DragDropEffects.Copy);
            Console.WriteLine("effect=" + effect);
        };
        src.MouseUp += (s,e) => {armed=false;};
        dst.DragEnter += (s,e) => {
            if ((string)e.Data.GetData(DataFormats.UnicodeText)==token)
                e.Effect = DragDropEffects.Copy;
        };
        dst.DragDrop += (s,e) => {
            if ((string)e.Data.GetData(DataFormats.UnicodeText)!=token) return;
            Console.WriteLine("received=" + token);
            right.Text = token;
            dst.Text = token + " received";
        };
        dst.Show();
        src.Shown += (s,e) => {src.Activate(); Console.WriteLine("ready");};
        Application.Run(src);
    }
}
