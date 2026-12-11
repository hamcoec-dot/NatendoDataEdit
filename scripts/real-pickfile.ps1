# Fill in the app's own "Open an encrypted file" dialog with window messages (no key presses).
param([string]$File)
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class Pick {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr h, P p, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] public static extern IntPtr SetText(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", EntryPoint="PostMessageW")] public static extern bool Post(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static IntPtr NameBox(IntPtr top) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(top, (h, l) => { var s = new StringBuilder(64); GetClassName(h, s, 64);
      if (s.ToString() == "Edit" && IsWindowVisible(h)) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
"@
$dlg = [IntPtr]::Zero
foreach ($i in 1..40) { $dlg = [Pick]::FindWindow("#32770", "Open an encrypted file"); if ($dlg -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 500 }
if ($dlg -eq [IntPtr]::Zero) { "no dialog"; exit 1 }
Start-Sleep -Milliseconds 800
$box = [Pick]::NameBox($dlg)
if ($box -eq [IntPtr]::Zero) { "no file box"; exit 1 }
[void][Pick]::SetText($box, 0x000C, [IntPtr]::Zero, $File)      # WM_SETTEXT
[void][Pick]::Post([Pick]::GetDlgItem($dlg, 1), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)  # BM_CLICK on Open
Start-Sleep -Milliseconds 800
if ([Pick]::FindWindow("#32770", "Open an encrypted file") -ne [IntPtr]::Zero) { "dialog still open"; exit 1 }
"picked"
