// Types snippet keywords into its own text box, the way a person would, and checks what
// the box ends up with. Built and run by run-expand.ps1; writes the results to args[0].
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

static class ExpandTest {
    [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk; public ushort scan; public uint flags; public uint time; public IntPtr extra; }
    [StructLayout(LayoutKind.Explicit, Size = 40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KEYBDINPUT ki; }
    [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();

    static void Send(ushort vk, ushort scan, uint flags) {
        var down = new INPUT { type = 1, ki = new KEYBDINPUT { vk = vk, scan = scan, flags = flags } };
        var up = new INPUT { type = 1, ki = new KEYBDINPUT { vk = vk, scan = scan, flags = flags | 2 } };
        SendInput(2, new[] { down, up }, Marshal.SizeOf(typeof(INPUT)));
    }
    // A fast typist: 40 ms a key.
    static void Text(string s) {
        // "\u0001" first: press real keys (US positions) instead of sending characters.
        bool keys = s.StartsWith("\u0001");
        foreach (char c in keys ? s.Substring(1) : s) {
            if (!keys) Send(0, c, 4);
            else if (c == ';') Send(0xBA, 0, 0);
            else Send((ushort)char.ToUpper(c), 0, 0);
            System.Threading.Thread.Sleep(40);
        }
    }
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
    static void Click(Control c) {
        var p = c.PointToScreen(new System.Drawing.Point(c.Width / 2, c.Height / 2));
        SetCursorPos(p.X, p.Y);
        mouse_event(2, 0, 0, 0, IntPtr.Zero);
        mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }

    [STAThread]
    static void Main(string[] args) {
        string today = DateTime.Now.ToString("yyyy-MM-dd");
        // typed, wanted; "\b" is a backspace key
        var cases = new List<string[]> {
            new[] { "warm up", "warm up" },
            new[] { "hi ;zqsig", "hi ;zqsig" },
            new[] { "hi ;zqsig ", "hi Best,\r\nSam " },
            new[] { ";zqsignature", "Sam Lamhix" },
            new[] { "a;zqsignature", "a;zqsignature" },
            new[] { "\u061Bar", "\u0645\u0631\u062D\u0628\u0627" },
            new[] { "x ;d", "x date " + today },
            new[] { "Say ;ZQSIGNATURE!", "Say Sam Lamhix!" },
            new[] { ";zqsignx\bature", "Sam Lamhix" },
            new[] { "\u0001ok ;zqsig ", "ok Best,\r\nSam " },
        };
        var output = new StringBuilder();
        int fails = 0, step = 0;
        var form = new Form { Text = "expand test", TopMost = true, Width = 500, Height = 300 };
        var box = new TextBox { Multiline = true, AcceptsReturn = true, Dock = DockStyle.Fill };
        form.Controls.Add(box);
        var timer = new Timer { Interval = 1200 };
        timer.Tick += (s, e) => {
            if (step == 0) {
                Send(0x12, 0, 0); // Alt: lets this app take the foreground
                SetForegroundWindow(form.Handle);
                box.Focus();
                output.AppendLine("foreground: " + (GetForegroundWindow() == form.Handle) + ", layout " + GetKeyboardLayout(0).ToString("x"));
            } else {
                if (step >= 2) {
                    var c = cases[step - 2];
                    bool ok = box.Text == c[1];
                    if (!ok) fails++;
                    output.AppendLine((ok ? "ok    " : "FAIL  ") + c[0].Replace("\b", "<bs>") + "  ->  [" + box.Text.Replace("\r\n", "\\n") + "]" + (ok ? "" : "  want [" + c[1].Replace("\r\n", "\\n") + "]"));
                }
                if (step - 1 >= cases.Count) {
                    output.AppendLine("fails: " + fails);
                    File.WriteAllText(args[0], output.ToString(), Encoding.UTF8);
                    timer.Stop();
                    form.Close();
                    return;
                }
                box.Clear();
                Click(box);
                foreach (var part in cases[step - 1][0].Split('\b')) {
                    if (part != cases[step - 1][0].Split('\b')[0]) Send(8, 0, 0);
                    Text(part);
                }
            }
            step++;
        };
        form.Shown += (s, e) => timer.Start();
        Application.Run(form);
    }
}
