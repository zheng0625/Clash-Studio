using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;

internal static class Launcher
{
    [STAThread]
    private static void Main()
    {
        string home = AppDomain.CurrentDomain.BaseDirectory;
        try
        {
            string desktop = Path.Combine(home, "ClashStudio.exe");
            if (File.Exists(desktop))
            {
                ProcessStartInfo native = new ProcessStartInfo(desktop);
                native.WorkingDirectory = home;
                native.UseShellExecute = false;
                Process.Start(native);
                return;
            }
            throw new FileNotFoundException("ClashStudio.exe is missing. Build the native desktop or extract a complete portable package.");
        }
        catch (Exception error)
        {
            MessageBox.Show(error.Message, "Clash Studio 1.0", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }
}
