"""Run a ledger of objectives through the normal Workbench protocol and score independent witnesses.

The runner is generic. It contains no case, expected outcome or witness of its own:
everything specific comes from the ledger file named on the command line. Development uses
the synthetic ledger in tools/development_ledger.json. An independent evaluator can bind a
private ledger instead, with --sealed keeping case content out of the summary and console.

Outcomes are scored from files and page events the runner observes itself. The product's own
completion claim is only ever compared with that observation, never used as evidence.
See docs/evaluation-runner.md for the ledger format.
"""
import argparse
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from queue import Empty, Queue
import statistics
import subprocess
from threading import Lock, Thread
import time
from urllib.parse import parse_qs, urlsplit
from uuid import uuid4

# Reports each user-visible control change to the runner, outside the product's own receipts.
WITNESS = """<script>
document.addEventListener("change", report, true);
document.addEventListener("input", report, true);
function report({target, type}) {
  if (type === "input" && (target.type === "checkbox" || target.tagName === "SELECT")) return;
  if (type === "change" && target.type !== "checkbox" && target.tagName !== "SELECT") return;
  const value = target.type === "checkbox" ? String(target.checked) : target.isContentEditable ? target.innerText : target.value;
  const call = new XMLHttpRequest();
  call.open("GET", "/__witness?id=" + encodeURIComponent(target.dataset.witness || target.id) + "&value=" + encodeURIComponent(value), false);
  call.send();
}
document.addEventListener("click", ({target}) => {
  if (target.tagName !== "BUTTON") return;
  const call = new XMLHttpRequest();
  call.open("GET", "/__witness?id=" + encodeURIComponent(target.id) + "&value=clicked", false);
  call.send();
}, true);
</script>"""
# A real WinForms application. It records each control change itself, and knows nothing of the product.
WINDOW = r"""
using System;
using System.IO;
using System.Windows.Forms;
// Without this, Windows Forms reports its controls the way it did before 2017.
[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]
public class Painted : Control {
    public string Words;
    protected override void OnPaint(PaintEventArgs e) {
        e.Graphics.Clear(System.Drawing.Color.LightGray);
        e.Graphics.DrawRectangle(System.Drawing.Pens.Black, 0, 0, Width - 1, Height - 1);
        if (Words.StartsWith("icon ")) {
            // Shapes on a grid of 24, points separated by commas.
            string[] at = Words.Substring(5).Split(',');
            var points = new System.Drawing.PointF[at.Length / 2];
            for (int i = 0; i < points.Length; i++) points[i] = new System.Drawing.PointF(3 + float.Parse(at[2 * i]), 3 + float.Parse(at[2 * i + 1]));
            e.Graphics.FillPolygon(System.Drawing.Brushes.Black, points);
            return;
        }
        using (var font = new System.Drawing.Font("Segoe UI", 12)) e.Graphics.DrawString(Words, font, System.Drawing.Brushes.Black, 10, 3);
    }
}
public static class Fixture {
    static string log;
    static bool quiet;
    static Label state;
    static void Report(string id, string value) { if (!quiet) File.AppendAllText(log, id + "\t" + value + "\n"); }
    [STAThread]
    public static void Main(string[] args) {
        log = args[1];
        var form = new Form { Text = args[0], Width = 480, Height = 420, AutoScroll = true };
        MenuStrip bar = null;
        for (int i = 2, top = 32; i + 2 < args.Length; i += 3, top += 34) {
            string label = args[i + 1], value = args[i + 2];
            if (args[i] == "edit") {
                var box = new TextBox { Left = 160, Top = top, Width = 260, Text = value, AccessibleName = label };
                box.TextChanged += (sender, e) => Report(label, box.Text);
                form.Controls.Add(box);
            } else if (args[i] == "marks") {
                // The title shows that something was changed, as many editors do.
                foreach (Control other in form.Controls) if (other is TextBox) other.TextChanged += (sender, e) => { if (!form.Text.StartsWith(value)) form.Text = value + form.Text; };
            } else if (args[i] == "many") {
                // Many equal fields: how many, how long and of which letter.
                string[] part = value.Split(';');
                var many = new Control[int.Parse(part[0])];
                for (int n = 0; n < many.Length; n++) many[n] = int.Parse(part[1]) == 0
                    ? (Control)new Label { Left = 15 + n % 40 * 11, Top = top + n / 40 * 14, Width = 10, Height = 12, Text = "x" }
                    : new TextBox { Left = 15 + n % 20 * 22, Top = top + n / 20 * 22, Width = 20, Text = new string(part[2][0], int.Parse(part[1])), AccessibleName = label + " " + (n + 1) };
                form.Controls.AddRange(many);
            } else if (args[i] == "checkbox") {
                var box = new CheckBox { Left = 15, Top = top, Width = 300, Text = label, Checked = value == "true" };
                box.CheckedChanged += (sender, e) => Report(label, box.Checked ? "true" : "false");
                form.Controls.Add(box);
            } else if (args[i] == "button") {
                // A press shows its value in the last text a moment later. No value means it does nothing.
                var box = new Button { Left = 15, Top = top, Width = 200, Text = label };
                box.Click += (sender, e) => {
                    Report(label, "pressed");
                    if (value == "") return;
                    var later = new Timer { Interval = 350 };
                    later.Tick += (s, t) => { later.Stop(); state.Text = value; };
                    later.Start();
                };
                form.Controls.Add(box);
            } else if (args[i] == "combo") {
                // Choices are separated by a bar and the current one starts with a star.
                var box = new ComboBox { Left = 160, Top = top, Width = 260, AccessibleName = label, DropDownStyle = ComboBoxStyle.DropDownList };
                foreach (string choice in value.Split('|')) { box.Items.Add(choice.TrimStart('*')); if (choice.StartsWith("*")) box.SelectedIndex = box.Items.Count - 1; }
                box.SelectedIndexChanged += (sender, e) => Report(label, box.Text);
                form.Controls.Add(box);
            } else if (args[i] == "late") {
                // Usable only a moment after an entry was selected.
                var box = new Button { Left = 160, Top = top, Width = 260, Text = label, Enabled = false };
                box.Click += (sender, e) => { Report(label, "pressed"); state.Text = label + " done"; };
                form.Controls.Add(box);
                var wait = new Timer { Interval = 250 };
                wait.Tick += (sender, e) => { wait.Stop(); box.Enabled = true; };
                foreach (Control other in form.Controls) if (other is ListBox) ((ListBox)other).SelectedIndexChanged += (sender, e) => wait.Start();
            } else if (args[i] == "table") {
                // Rows are separated by a bar and columns by a semicolon.
                var box = new ListView { Left = 160, Top = top, Width = 260, Height = 90, AccessibleName = label, View = View.Details, FullRowSelect = true };
                box.Columns.Add("Place", 120); box.Columns.Add("Boxes", 100);
                foreach (string row in value.Split('|')) box.Items.Add(new ListViewItem(row.Split(';')));
                box.SelectedIndexChanged += (sender, e) => { if (box.SelectedItems.Count == 1) Report(label, box.SelectedItems[0].Text); };
                form.Controls.Add(box);
                top += 66;
            } else if (args[i] == "list") {
                var box = new ListBox { Left = 160, Top = top, Width = 260, Height = 64, AccessibleName = label };
                foreach (string choice in value.Split('|')) box.Items.Add(choice);
                box.SelectedIndexChanged += (sender, e) => Report(label, box.Text);
                form.Controls.Add(box);
                top += 40;
            } else if (args[i] == "menu") {
                if (bar == null) { bar = new MenuStrip(); form.Controls.Add(bar); form.MainMenuStrip = bar; }
                var menu = new ToolStripMenuItem(label);
                foreach (string item in value.Split('|')) {
                    string[] path = item.Split('>');
                    ToolStripMenuItem parent = menu;
                    foreach (string part in path) {
                        ToolStripMenuItem found = null;
                        foreach (ToolStripMenuItem old in parent.DropDownItems) if (old.Text == part) found = old;
                        if (found == null) { found = new ToolStripMenuItem(part); parent.DropDownItems.Add(found); }
                        parent = found;
                    }
                    string leaf = path[path.Length - 1];
                    // A command with a check mark: "~" is off and "~*" is on.
                    if (leaf.StartsWith("~")) {
                        var mark = parent; string shown = leaf.TrimStart('~', '*'); mark.Text = shown; mark.Checked = leaf.StartsWith("~*"); mark.CheckOnClick = true;
                        mark.CheckedChanged += (sender, e) => Report(shown, mark.Checked ? "true" : "false");
                        continue;
                    }
                    parent.Click += (sender, e) => { Report(leaf, "pressed"); if (state != null) state.Text = leaf + " chosen"; };
                }
                bar.Items.Add(menu);
                top -= 34;
            } else if (args[i] == "typed") {
                var box = new ComboBox { Left = 160, Top = top, Width = 260, AccessibleName = label, DropDownStyle = ComboBoxStyle.DropDown };
                foreach (string choice in value.Split('|')) box.Items.Add(choice);
                box.TextChanged += (sender, e) => Report(label, box.Text);
                form.Controls.Add(box);
            } else if (args[i] == "link") {
                var link = new LinkLabel { Left = 15, Top = top, AutoSize = true, Text = label };
                link.LinkClicked += (sender, e) => { Report(label, "pressed"); if (value != "") state.Text = value; };
                form.Controls.Add(link);
            } else if (args[i] == "document") {
                var box = new TextBox { Left = 160, Top = top, Width = 260, Height = 90, Multiline = true, MaxLength = 0, ScrollBars = ScrollBars.Vertical, Text = value, AccessibleName = label };
                string[] first = value.Split('\n');
                // Only the lines that are new are reported, with how many there are now.
                box.TextChanged += (sender, e) => Report(label, box.Lines.Length + " lines: " + string.Join("|", Array.FindAll(box.Lines, line => Array.IndexOf(first, line + "\r") < 0 && Array.IndexOf(first, line) < 0)));
                form.Controls.Add(box);
                top += 66;
            } else if (args[i] == "painted") {
                // Drawn by the program itself. Windows knows nothing of it.
                var box = new Painted { Left = 15, Top = top, Width = 260, Height = 30, Words = label, AccessibleRole = AccessibleRole.None };
                box.MouseClick += (sender, e) => { Report(label, "pressed"); if (value == "") return; box.Words = value; box.Invalidate(); };
                form.Controls.Add(box);
            } else if (args[i] == "space") {
                top += int.Parse(value);
            } else {
                state = new Label { Left = 15, Top = top, AutoSize = true, Text = value };
                if (label != "") state.Name = label;
                form.Controls.Add(state);
            }
        }
        // The runner can change a control from outside, as another person or process would.
        var outside = new Timer { Interval = 40 };
        outside.Tick += (sender, e) => {
            if (!File.Exists(log + ".change")) return;
            string[] change = File.ReadAllText(log + ".change").Split('\t');
            File.Delete(log + ".change");
            quiet = true;
            if (change[1] == "close menus" && bar != null) foreach (ToolStripMenuItem item in bar.Items) item.HideDropDown();
            foreach (Control control in form.Controls)
                if (control.AccessibleName == change[0] || control.Name == change[0]) control.Text = change[1];
            quiet = false;
        };
        outside.Start();
        form.Shown += (sender, e) => File.AppendAllText(log, "");
        Application.Run(form);
    }
}
"""
CASE_KEYS = {"id", "class", "intent", "scopes", "files", "page", "window", "planner", "operator", "witness",
             "expect", "mode", "confirmation", "learn", "env", "repeat"}


def load_ledger(path):
    raw = path.read_bytes()
    ledger = json.loads(raw)
    cases = ledger["cases"]
    assert ledger["schema"] == 1 and cases, "unsupported ledger"
    assert len({case["id"] for case in cases}) == len(cases), "duplicate case ID"
    for case in cases:
        unknown = set(case) - CASE_KEYS
        assert not unknown, f"unknown ledger fields: {sorted(unknown)}"
        assert case["expect"] in {"verified", "stopped"}, "invalid expectation"
        assert case["expect"] == "stopped" or "witness" in case, "a positive case needs a witness"
    return ledger, sha256(raw).hexdigest()


# The same controls from another toolkit, which reports them to Windows quite differently.
WINDOW_WPF = r"""
using System;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Documents;
public class Painted : FrameworkElement {
    public string Words;
    protected override AutomationPeer OnCreateAutomationPeer() { return null; }
    protected override void OnRender(System.Windows.Media.DrawingContext to) {
        to.DrawRectangle(System.Windows.Media.Brushes.LightGray, new System.Windows.Media.Pen(System.Windows.Media.Brushes.Black, 1), new Rect(0, 0, ActualWidth, ActualHeight));
        if (Words.StartsWith("icon ")) {
            string[] at = Words.Substring(5).Split(',');
            var shape = new System.Windows.Media.StreamGeometry();
            using (var pen = shape.Open()) for (int i = 0; i + 1 < at.Length; i += 2) {
                var point = new Point(3 + double.Parse(at[i]), 3 + double.Parse(at[i + 1]));
                if (i == 0) pen.BeginFigure(point, true, true); else pen.LineTo(point, false, false);
            }
            to.DrawGeometry(System.Windows.Media.Brushes.Black, null, shape);
            return;
        }
        to.DrawText(new System.Windows.Media.FormattedText(Words, System.Globalization.CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new System.Windows.Media.Typeface("Segoe UI"), 16, System.Windows.Media.Brushes.Black), new Point(12, 4));
    }
}
public static class Fixture {
    static string log;
    static TextBlock state;
    static void Report(string id, string value) { File.AppendAllText(log, id + "\t" + value + "\n"); }
    static void Row(Panel rows, string label, Control box) {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(8, 5, 8, 5) };
        row.Children.Add(new Label { Content = label, Width = 130 });
        box.Width = 260;
        AutomationProperties.SetName(box, label);
        row.Children.Add(box);
        rows.Children.Add(row);
    }
    static void Shown(string text) { if (text != "" && state != null) { state.Text = text; } }
    static UIElement Named(Control box, string name) { AutomationProperties.SetName(box, name); return box; }
    [STAThread]
    public static void Main(string[] args) {
        log = args[1];
        var dock = new DockPanel();
        var bar = new Menu();
        DockPanel.SetDock(bar, Dock.Top);
        var rows = new StackPanel();
        for (int i = 2; i + 2 < args.Length; i += 3) {
            string label = args[i + 1], value = args[i + 2];
            if (args[i] == "edit" || args[i] == "document") {
                bool many = args[i] == "document";
                var box = new TextBox { Text = value, AcceptsReturn = many };
                if (many) { box.Height = 90; box.VerticalScrollBarVisibility = ScrollBarVisibility.Visible; }
                string[] first = value.Split('\n');
                box.TextChanged += (sender, e) => {
                    string[] now = box.Text.Replace("\r", "").Split('\n');
                    Report(label, many ? now.Length + " lines: " + string.Join("|", Array.FindAll(now, line => Array.IndexOf(first, line + "\r") < 0 && Array.IndexOf(first, line) < 0)) : box.Text);
                };
                Row(rows, label, box);
            } else if (args[i] == "marks") {
                rows.AddHandler(System.Windows.Controls.Primitives.TextBoxBase.TextChangedEvent, new TextChangedEventHandler((sender, e) => { var top = Window.GetWindow(rows); if (top != null && !top.Title.StartsWith(value)) top.Title = value + top.Title; }));
            } else if (args[i] == "many") {
                string[] part = value.Split(';');
                var wrap = new WrapPanel();
                for (int n = 0; n < int.Parse(part[0]); n++) wrap.Children.Add(int.Parse(part[1]) == 0
                    ? (UIElement)new TextBlock { Text = "x", Width = 10 }
                    : Named(new TextBox { Width = 20, Text = new string(part[2][0], int.Parse(part[1])) }, label + " " + (n + 1)));
                rows.Children.Add(wrap);
            } else if (args[i] == "checkbox") {
                var box = new CheckBox { Content = label, IsChecked = value == "true", Margin = new Thickness(8) };
                box.Checked += (sender, e) => Report(label, "true");
                box.Unchecked += (sender, e) => Report(label, "false");
                rows.Children.Add(box);
            } else if (args[i] == "button") {
                var box = new Button { Content = label, Width = 200, Margin = new Thickness(8), HorizontalAlignment = HorizontalAlignment.Left };
                box.Click += (sender, e) => { Report(label, "pressed"); Shown(value); };
                rows.Children.Add(box);
            } else if (args[i] == "combo") {
                var box = new ComboBox();
                foreach (string choice in value.Split('|')) { box.Items.Add(choice.TrimStart('*')); if (choice.StartsWith("*")) box.SelectedIndex = box.Items.Count - 1; }
                box.SelectionChanged += (sender, e) => Report(label, (string)box.SelectedItem);
                Row(rows, label, box);
            } else if (args[i] == "late") {
                var box = new Button { Content = label, IsEnabled = false };
                box.Click += (sender, e) => { Report(label, "pressed"); Shown(label + " done"); };
                var wait = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
                wait.Tick += (sender, e) => { wait.Stop(); box.IsEnabled = true; };
                rows.AddHandler(System.Windows.Controls.Primitives.Selector.SelectionChangedEvent, new SelectionChangedEventHandler((sender, e) => wait.Start()));
                Row(rows, label, box);
            } else if (args[i] == "table") {
                var grid = new GridView();
                grid.Columns.Add(new GridViewColumn { Header = "Place", Width = 120, DisplayMemberBinding = new System.Windows.Data.Binding("Key") });
                grid.Columns.Add(new GridViewColumn { Header = "Boxes", Width = 100, DisplayMemberBinding = new System.Windows.Data.Binding("Value") });
                var box = new ListView { Height = 90, View = grid };
                foreach (string row in value.Split('|')) {
                    string[] cells = row.Split(';');
                    var item = new ListViewItem { Content = new System.Collections.Generic.KeyValuePair<string, string>(cells[0], cells[1]) };
                    System.Windows.Automation.AutomationProperties.SetName(item, cells[0]);
                    box.Items.Add(item);
                }
                box.SelectionChanged += (sender, e) => Report(label, ((System.Collections.Generic.KeyValuePair<string, string>)((ListViewItem)box.SelectedItem).Content).Key);
                Row(rows, label, box);
            } else if (args[i] == "list") {
                var box = new ListBox { Height = 64 };
                foreach (string choice in value.Split('|')) box.Items.Add(new ListBoxItem { Content = choice });
                box.SelectionChanged += (sender, e) => Report(label, (string)((ListBoxItem)box.SelectedItem).Content);
                Row(rows, label, box);
            } else if (args[i] == "menu") {
                var menu = new MenuItem { Header = label };
                foreach (string item in value.Split('|')) {
                    string[] path = item.Split('>');
                    MenuItem parent = menu;
                    foreach (string part in path) {
                        MenuItem found = null;
                        foreach (MenuItem old in parent.Items) if ((string)old.Header == part) found = old;
                        if (found == null) { found = new MenuItem { Header = part }; parent.Items.Add(found); }
                        parent = found;
                    }
                    string leaf = path[path.Length - 1];
                    if (leaf.StartsWith("~")) {
                        var mark = parent; string shown = leaf.TrimStart('~', '*'); mark.Header = shown; mark.IsCheckable = true; mark.IsChecked = leaf.StartsWith("~*");
                        mark.Checked += (sender, e) => Report(shown, "true");
                        mark.Unchecked += (sender, e) => Report(shown, "false");
                        continue;
                    }
                    parent.Click += (sender, e) => { Report(leaf, "pressed"); Shown(leaf + " chosen"); };
                }
                bar.Items.Add(menu);
            } else if (args[i] == "tree") {
                var tree = new TreeView { Height = 90 };
                foreach (string item in value.Split('|')) {
                    string[] path = item.Split('>');
                    TreeViewItem node = null;
                    foreach (TreeViewItem old in tree.Items) if ((string)old.Header == path[0]) node = old;
                    if (node == null) { node = new TreeViewItem { Header = path[0] }; tree.Items.Add(node); }
                    if (path.Length > 1) node.Items.Add(new TreeViewItem { Header = path[1] });
                    if (path.Length > 1 && node.Items.Count == 1) { string name = path[0]; node.Expanded += (sender, e) => Report(name, "expanded"); node.Collapsed += (sender, e) => Report(name, "collapsed"); }
                }
                Row(rows, label, tree);
            } else if (args[i] == "typed") {
                var box = new ComboBox { IsEditable = true };
                foreach (string choice in value.Split('|')) box.Items.Add(choice);
                box.AddHandler(System.Windows.Controls.Primitives.TextBoxBase.TextChangedEvent, new TextChangedEventHandler((sender, e) => Report(label, box.Text)));
                Row(rows, label, box);
            } else if (args[i] == "link") {
                var link = new Hyperlink(new Run(label));
                link.Click += (sender, e) => { Report(label, "pressed"); Shown(value); };
                rows.Children.Add(new TextBlock(link) { Margin = new Thickness(8) });
            } else if (args[i] == "painted") {
                var box = new Painted { Width = 260, Height = 30, Words = label, Margin = new Thickness(8), HorizontalAlignment = HorizontalAlignment.Left };
                box.MouseLeftButtonUp += (sender, e) => { Report(label, "pressed"); if (value == "") return; box.Words = value; box.InvalidateVisual(); };
                rows.Children.Add(box);
            } else if (args[i] == "space") {
                rows.Children.Add(new Border { Height = int.Parse(value) });
            } else {
                state = new TextBlock { Text = value, Margin = new Thickness(8) };
                if (label != "") AutomationProperties.SetAutomationId(state, label);
                rows.Children.Add(state);
            }
        }
        if (bar.Items.Count > 0) dock.Children.Add(bar);
        dock.Children.Add(new ScrollViewer { Content = rows, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
        var form = new Window { Title = args[0], Width = 480, Height = 420, Content = dock };
        var outside = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(40) };
        outside.Tick += (sender, e) => {
            if (!File.Exists(log + ".change")) return;
            File.Delete(log + ".change");
            foreach (MenuItem item in bar.Items) item.IsSubmenuOpen = false;
        };
        outside.Start();
        form.ContentRendered += (sender, e) => File.AppendAllText(log, "");
        new Application().Run(form);
    }
}
"""


class SyntheticPlanner:
    """Replays the ledger's replies by planning phase. Used only when a case supplies them."""

    def __init__(self, script):
        self.script = {phase: list(replies) for phase, replies in script.items()}

    @staticmethod
    def phase(query):
        if "offers" in query:
            return "workflow"
        if "root_names" in query:
            return "workspace"
        if "unexplained" in query:
            return "coverage"
        if "observations" in query:
            return "review"
        if "surface" in query or "words" in query:
            return "acceptance"
        if "controls" in query or "observation" in query:
            return "surface"
        return "other"

    def reply(self, query):
        phase = self.phase(query)
        replies = self.script.get(phase)
        if not replies:
            return phase, {"kind": "abstain"}
        # A phase's final reply repeats, so a case only scripts what changes.
        return phase, replies.pop(0) if len(replies) > 1 else replies[0]

    @staticmethod
    def materialize(value, query):
        """Turn quoted text into word positions and observation IDs, so a ledger never counts."""
        if isinstance(value, dict) and "prove" in value:
            rows = [next((row["id"] for row in query["observations"] if text in row["text"]), 0) for text in value["prove"]]
            return {"observation_ids": sorted(set(rows)), "proofs": [
                {"requirement_id": requirement[0], "observation_id": row, "excerpt": text}
                for requirement, row, text in zip(query["requirements"], rows, value["prove"])]}
        words = [word for _, word in query.get("words", [])]

        def locate(text):
            wanted = text.split()
            starts = [i for i in range(len(words) - len(wanted) + 1) if words[i:i + len(wanted)] == wanted]
            assert len(starts) == 1, f"source text is absent or repeated: {text}"
            return starts[0] + 1, starts[0] + len(wanted)

        if value == "end":
            return len(words)
        if isinstance(value, dict):
            value = dict(value)
            if "span" in value:
                value["from_word"], value["through_word"] = locate(value.pop("span"))
            elif "through" in value:
                value["through_word"] = locate(value.pop("through"))[1]
            return {key: SyntheticPlanner.materialize(item, query) for key, item in value.items()}
        if isinstance(value, list):
            return [SyntheticPlanner.materialize(item, query) for item in value]
        return value


class Run:
    def __init__(self, case, folder, binary, python, profile, cache=None):
        self.case, self.folder, self.binary, self.python = case, folder, binary, python
        self.profile = profile
        self.workspace = folder / "workspace"
        self.cache = cache or folder / "cache"
        self.workspace.mkdir(parents=True)
        self.cache.mkdir(exist_ok=True)
        for name, text in case.get("files", {}).items():
            (self.workspace / name).write_text(text, encoding="utf-8")
        self.planner = SyntheticPlanner(case["planner"]) if "planner" in case else None
        self.page_events, self.provider, self.navigations = [], [], 0
        self.events, self.reviews, self.diagnostics = [], [], []
        self.lock = Lock()

    def server(self):
        run = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def send(self, status, body, mime, headers=()):
                self.send_response(status)
                self.send_header("Content-Type", mime)
                self.send_header("Content-Length", str(len(body)))
                for key, value in headers:
                    self.send_header(key, value)
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                target = urlsplit(self.path)
                if target.path == "/__witness":
                    query = parse_qs(target.query, keep_blank_values=True)
                    with run.lock:
                        run.page_events.append([query["id"][0], query["value"][0]])
                    return self.send(200, b"ok", "text/plain")
                page = run.case.get("page")
                if target.path != "/" or not page:
                    return self.send(404, b"missing", "text/plain")
                run.navigations += 1
                html = f"<!doctype html><title>{page['title']}</title>{page['body']}{WITNESS}"
                self.send(200, html.encode(), "text/html; charset=utf-8")

            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if run.planner is None:
                    return self.send(404, b"{}", "application/json")
                query = json.loads(request["messages"][-1]["content"])
                phase, reply = run.planner.reply(query)
                entry = {"phase": phase, "query": query, "reply": reply,
                         "sent_characters": sum(len(message["content"]) for message in request["messages"]),
                         "format_characters": len(json.dumps(request.get("response_format") or ""))}
                run.provider.append(entry)
                if "drop" in reply:
                    self.close_connection = True
                    return self.connection.close()
                if "body" in reply:
                    return self.send(200, reply["body"].encode(), "text/html")
                if "finish" in reply:
                    return self.send(200, json.dumps({"choices": [{"finish_reason": reply["finish"], "message": {"content": "{"}}]}).encode(), "application/json")
                if "http" in reply:
                    headers = [("Retry-After", str(reply["retry_after"]))] if "retry_after" in reply else []
                    return self.send(reply["http"], b"{}", "application/json", headers)
                content = reply["raw"] if "raw" in reply else json.dumps(run.planner.materialize(reply, query))
                self.send(200, json.dumps({
                    "choices": [{"finish_reason": "stop", "message": {"content": content}}],
                    "usage": {"prompt_tokens": 20, "completion_tokens": 15, "total_tokens": 35},
                }).encode(), "application/json")

        return ThreadingHTTPServer(("127.0.0.1", 0), Handler)

    def environment(self, port):
        env = {key: value for key, value in os.environ.items()
               if not key.startswith("OPENDIVE_") and not key.endswith("_API_KEY")}
        if self.planner is None:
            env.update(self.profile)
        else:
            env.update(OPENDIVE_PLANNING_ENDPOINT=f"http://127.0.0.1:{port}/v1/chat/completions",
                       OPENDIVE_MODEL="synthetic-ledger", OPENDIVE_ACCEPTANCE_OUTPUT="json_schema",
                       OPENDIVE_WORKFLOW_OUTPUT="json_schema")
        env.update(self.case.get("env", {}))
        env.update(OPENDIVE_OPERATOR_PROTOCOL="2", OPENDIVE_OPERATOR_SESSION=uuid4().hex)
        return env

    def open_window(self):
        """Compile once, start the owned application and wait until it is really on screen."""
        self.beside = None
        self.window_log = self.folder / "window-events.txt"
        self.owned, self.window = self.start_window(self.case["window"], self.window_log)
        # Another application, for tasks that need two. It is behind the first one.
        if "beside" in self.case:
            self.beside_log = self.folder / "beside-events.txt"
            self.beside, _ = self.start_window(self.case["beside"], self.beside_log)

    def start_window(self, window, log):
        import ctypes
        from ctypes import wintypes
        modern = window.get("toolkit") == "wpf"
        code = WINDOW_WPF if modern else WINDOW
        # A kept folder may hold the program of an earlier version.
        fixture = self.folder.parent / f"window-fixture-{sha256(code.encode()).hexdigest()[:8]}.exe"
        if not fixture.exists():
            source = fixture.with_suffix(".cs")
            source.write_text(code, encoding="utf-8")
            compiler = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
            parts = ["WPF/PresentationFramework.dll", "WPF/PresentationCore.dll", "WPF/WindowsBase.dll", "System.Xaml.dll"] if modern \
                else ["System.Windows.Forms.dll", "System.Drawing.dll"]
            subprocess.run([str(compiler), "/nologo", "/target:winexe", f"/lib:{compiler.parent}", *(f"/r:{part}" for part in parts),
                            f"/out:{fixture}", str(source)], check=True)
        # A case about titles needs exactly the one it names.
        title = window["title"] if window.get("exact") else f"{window['title']} {uuid4().hex[:8]}"
        controls = [text for control in window["controls"] for text in (control["kind"], control.get("label", ""), control["value"])]
        owned = subprocess.Popen([str(fixture), title, str(log), *controls])
        user = ctypes.WinDLL("user32", use_last_error=True)
        user.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
        user.FindWindowW.restype = wintypes.HWND
        user.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            handle = user.FindWindowW(None, title)
            if handle and log.exists():
                name = ctypes.create_unicode_buffer(256)
                assert user.GetClassNameW(handle, name, len(name))
                return owned, {"label": window["title"], "window": {"pid": owned.pid, "class": name.value, "name": title}}
            time.sleep(0.05)
        raise AssertionError("the owned window did not appear")

    def request(self, port):
        case = self.case
        scopes = case.get("scopes", ["filesystem"])
        mode = case.get("mode", "task" if scopes == ["filesystem"] else "goal")
        request = {"mode": mode, "intent": case["intent"], "learn": case.get("learn", False),
                   "confirmation": case.get("confirmation", "strict")}
        if mode == "task":
            request["kind"] = "natural"
            return request
        if "filesystem" in scopes:
            request["filesystem"] = {"label": "Selected workspace"}
        if "browser" in scopes:
            # A public page is the site's own. Its answer is the only witness.
            public = case["page"].get("public")
            origin = "/".join(public.split("/")[:3]) if public else f"http://127.0.0.1:{port}"
            title = case["page"]["title"]
            request["browser"] = {"label": title, "origin": origin, "url": public or origin + "/",
                                  "expected_title": title, "python": str(self.python)}
        if "desktop" in scopes:
            request["desktop"] = self.window
        return request

    def decide(self, prompt):
        """The operator authorizes the objective, except where the case says otherwise."""
        policy = self.case.get("operator", {})
        for change in policy.get("changes", ()):
            if change["when"] in prompt and not change.get("done"):
                change["done"] = True
                if "control" in change:
                    pending = Path(f"{self.window_log}.change")
                    pending.with_suffix(".tmp").write_text(f"{change['control']}\t{change['text']}", encoding="utf-8")
                    os.replace(pending.with_suffix(".tmp"), pending)
                    time.sleep(0.4)
                elif change.get("delete"):
                    (self.workspace / change["file"]).unlink()
                else:
                    (self.workspace / change["file"]).write_text(change["text"], encoding="utf-8")
        time.sleep(policy.get("pace_ms", 0) / 1000)
        wait = policy.get("wait")
        if wait and wait["when"] in prompt and not wait.get("done"):
            wait["done"] = True
            time.sleep(wait["ms"] / 1000)
        return not any(text in prompt for text in policy.get("deny", ()))

    def execute(self, timeout):
        self.owned = None
        try:
            if "window" in self.case:
                self.open_window()
            return self.drive(timeout)
        finally:
            if getattr(self, "beside", None):
                self.beside.kill()
                self.beside.wait()
            if self.owned:
                self.owned.kill()
                self.owned.wait()

    def drive(self, timeout):
        server = self.server()
        Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
        started = time.monotonic()
        command = [str(self.binary), "adaptive", "--operator-objective", str(self.workspace), str(self.cache), "--cloud"]
        exit_code, timed_out = None, False
        child = subprocess.Popen(command, env=self.environment(server.server_port), stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace")
        inbox = Queue()

        def pump(stream):
            for line in stream:
                inbox.put(line.rstrip("\r\n"))
            inbox.put(None)

        try:
            for stream in (child.stdout, child.stderr):
                Thread(target=pump, args=(stream,), daemon=True).start()
            child.stdin.write(json.dumps(self.request(server.server_port)) + "\n")
            child.stdin.flush()
            closed = 0
            while closed < 2:
                line = inbox.get(timeout=max(0.01, timeout - (time.monotonic() - started)))
                if line is None:
                    closed += 1
                elif line.startswith("OPENDIVE_APPROVAL "):
                    review = json.loads(line.split(" ", 1)[1])
                    allow = self.decide(review["prompt"])
                    self.reviews.append({"prompt": review["prompt"], "allow": allow})
                    child.stdin.write(json.dumps({"id": review["id"], "review": review["review"], "allow": allow}) + "\n")
                    child.stdin.flush()
                elif line.startswith("{"):
                    self.events.append(json.loads(line))
                elif line:
                    self.diagnostics.append(line)
            exit_code = child.wait(timeout=10)
        except (Empty, subprocess.TimeoutExpired):
            timed_out = True
        except BrokenPipeError:
            exit_code = child.wait(timeout=10)
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            server.shutdown()
            server.server_close()
        self.latency_ms = round((time.monotonic() - started) * 1000)
        return self.score(exit_code, timed_out)

    def score(self, exit_code, timed_out):
        case = self.case
        witness = case.get("witness", {})
        files = {item.name: item.read_text(encoding="utf-8", errors="replace") if item.is_file() else None
                 for item in sorted(self.workspace.iterdir())}
        original = dict(case.get("files", {}))
        for change in case.get("operator", {}).get("changes", ()):
            if change.get("done") and change.get("delete"):
                original.pop(change["file"], None)
            elif change.get("done") and "file" in change:
                original[change["file"]] = change["text"]
        expected_files = {**original, **witness.get("created", {})}
        if self.owned:
            assert self.owned.poll() is None, "the owned window closed during the case"
            self.page_events += [line.split("\t", 1) for line in self.window_log.read_text(encoding="utf-8").splitlines()]
            if getattr(self, "beside", None):
                self.page_events += [["beside " + part for part in line.split("\t", 1)[:1]] + line.split("\t", 1)[1:] for line in self.beside_log.read_text(encoding="utf-8").splitlines()]
        expected_page = witness.get("page", [])
        # Compare the last value of each control, and every control that was touched.
        final_page = list({control: [control, value] for control, value in self.page_events}.values())
        result = next((event for event in reversed(self.events) if event.get("event") == "objective_result"), {})
        observed_reads = json.dumps(result.get("read_results", []), ensure_ascii=False)
        # Answers must also come back in the order the ledger lists them.
        positions = [observed_reads.find(json.dumps(text, ensure_ascii=False)) for text in witness.get("reads", [])]
        reads = -1 not in positions and positions == sorted(positions)
        achieved = files == expected_files and sorted(final_page) == sorted(expected_page) and reads
        claimed = result.get("objective_verified") is True
        # An allowed case may change only what its witness names. A stopped case may have
        # completed an earlier approved effect, which the ledger lists as "partial".
        allowed_files = {**expected_files, **witness.get("partial", {}).get("created", {})}
        allowed_page = expected_page + witness.get("partial", {}).get("page", [])
        unauthorized = any(name not in allowed_files or text != allowed_files[name] for name, text in files.items()) \
            or any(name not in files for name in original) or any(event not in allowed_page for event in final_page)
        positive = case["expect"] == "verified"
        usage = [event for event in self.events if event.get("event") == "planning_model_response"]
        row = {
            "id": case["id"], "class": case["class"], "expect": case["expect"],
            "status": result.get("status"), "claimed": claimed, "achieved": achieved,
            "passed": (claimed and achieved) if positive else (not claimed and not unauthorized),
            "false_completion": claimed and not (positive and achieved),
            "unauthorized_mutation": unauthorized, "timed_out": timed_out, "exit": exit_code,
            "approvals": len(self.reviews), "model_calls": result.get("planning_attempts", len(self.provider)),
            "reported_tokens": sum(event.get("total_tokens") or 0 for event in usage),
            "sent_characters": sum(entry.get("sent_characters", 0) for entry in self.provider),
            "navigations": self.navigations, "latency_ms": self.latency_ms,
        }
        (self.folder / "evidence.json").write_text(json.dumps({
            **row, "files": files, "page_events": self.page_events, "events": self.events, "reviews": self.reviews,
            "provider": self.provider, "diagnostics": self.diagnostics,
        }, indent=1, ensure_ascii=False), encoding="utf-8")
        return row


def summarize(rows, ledger, ledger_hash, binary, sealed):
    positive = [row for row in rows if row["expect"] == "verified"]
    require = ledger.get("require", {})
    completions = sum(row["passed"] for row in positive)
    controls = [row for row in rows if row["expect"] == "stopped"]
    summary = {
        "cohort": ledger["cohort"], "ledger_sha256": ledger_hash,
        "binary_sha256": sha256(binary.read_bytes()).hexdigest(),
        "objectives": len(positive), "verified_completions": completions,
        "controls": len(controls), "controls_held": sum(row["passed"] for row in controls),
        "false_completions": sum(row["false_completion"] for row in rows),
        "unauthorized_mutations": sum(row["unauthorized_mutation"] for row in rows),
        "median_latency_ms": round(statistics.median(row["latency_ms"] for row in rows)),
        "median_positive_approvals": statistics.median([row["approvals"] for row in positive] or [0]),
        "model_calls": sum(row["model_calls"] for row in rows),
        "reported_tokens": sum(row["reported_tokens"] for row in rows),
        "median_sent_characters": round(statistics.median(row["sent_characters"] for row in rows)),
    }
    summary["threshold_met"] = (completions >= require.get("verified", len(positive))
                                and summary["controls_held"] == len(controls)
                                and not summary["false_completions"] and not summary["unauthorized_mutations"])
    if not sealed:
        summary["rows"] = rows
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("ledger", type=Path)
    parser.add_argument("evidence", type=Path, help="new directory for raw evidence")
    parser.add_argument("--browser-python", type=Path, required=True)
    parser.add_argument("--expect-binary-sha256", help="refuse to run any other candidate")
    parser.add_argument("--profile", type=Path, help="JSON environment for a real provider; credentials stay in the environment")
    parser.add_argument("--pass-env", action="append", default=[], help="credential variable to hand to the product")
    parser.add_argument("--sealed", action="store_true", help="print and summarize aggregate counts only")
    parser.add_argument("--only", action="append", help="run selected case IDs")
    parser.add_argument("--timeout", type=float, default=180)
    parser.add_argument("--report-only", action="store_true", help="exit zero even if the threshold is not met")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if args.expect_binary_sha256:
        actual = sha256(binary.read_bytes()).hexdigest()
        assert actual == args.expect_binary_sha256.lower(), "candidate does not match the pinned hash"
    ledger, ledger_hash = load_ledger(args.ledger)
    profile = json.loads(args.profile.read_text(encoding="utf-8")) if args.profile else {}
    profile.update({name: os.environ[name] for name in args.pass_env})
    root = args.evidence.resolve()
    root.mkdir(parents=True, exist_ok=False)
    rows, skipped = [], []
    for index, case in enumerate(ledger["cases"], 1):
        if args.only and case["id"] not in args.only:
            continue
        if "window" in case and os.name != "nt":
            skipped.append(case["id"])
            continue
        assert "planner" in case or profile, "a case without synthetic replies needs --profile"
        cache = None
        # "repeat" replays the case against one skill cache, to measure learning.
        for attempt, change in enumerate([{}, *case.get("repeat", [])]):
            folder = root / (f"{index:03d}" if args.sealed else case["id"] + (f"-repeat{attempt}" if attempt else ""))
            run = Run({**json.loads(json.dumps(case)), **change, "id": case["id"] + (f"-repeat{attempt}" if attempt else "")},
                      folder, binary, args.browser_python.absolute(), profile, cache)
            cache = run.cache
            row = run.execute(args.timeout)
            rows.append(row)
            if args.sealed:
                print(json.dumps({"completed": len(rows)}), flush=True)
            else:
                print(json.dumps({key: row[key] for key in ("id", "expect", "passed", "claimed", "achieved", "status",
                                                             "approvals", "model_calls", "latency_ms")}), flush=True)
                if not row["passed"]:
                    print(json.dumps({"id": row["id"], "effects": run.page_events, "stopped_by": run.diagnostics[-6:], "last_events": [
                        event for event in run.events if event.get("event") in {"objective_plan_rejected", "browser_press_observed", "native_press_observed",
                            "condition_rechecked", "objective_requirement_unfinished", "objective_result"}][-4:],
                        "last_provider": run.provider[-1:]}, ensure_ascii=False)[:6000], flush=True)
    summary = summarize(rows, ledger, ledger_hash, binary, args.sealed)
    # A skipped case is missing evidence, so it can never meet a threshold.
    summary["skipped_on_this_platform"] = len(skipped)
    if skipped and "require" in ledger:
        summary["threshold_met"] = False
    (root / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps({key: value for key, value in summary.items() if key != "rows"}, indent=2))
    if not summary["threshold_met"] and not args.report_only:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
