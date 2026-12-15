# Runs a driver script on a hidden desktop (never switched to) and prints what it wrote.
# Only app processes whose exe lies under -Own (the test copy's folder) are stopped afterwards: never the user's own app.
param([string]$Script,[int]$TimeoutSec=170,[string]$Own="$PSScriptRoot")
Add-Type @"
using System;using System.Runtime.InteropServices;
public class HD{
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]public struct SI{public int cb;public string r;public string desk;public string title;public int x,y,xs,ys,xc,yc,fa,fl;public short sw,r2;public IntPtr r3,i,o,e;}
 [StructLayout(LayoutKind.Sequential)]public struct PI{public IntPtr p,t;public int pid,tid;}
 [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]public static extern IntPtr CreateDesktopW(string n,IntPtr d,IntPtr m,int f,uint a,IntPtr s);
 [DllImport("user32.dll")]public static extern bool CloseDesktop(IntPtr h);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]public static extern bool CreateProcessW(string a,System.Text.StringBuilder c,IntPtr p,IntPtr t,bool i,uint f,IntPtr e,string d,ref SI s,out PI pi);
 [DllImport("kernel32.dll")]public static extern uint WaitForSingleObject(IntPtr h,uint ms);
 [DllImport("kernel32.dll")]public static extern bool TerminateProcess(IntPtr h,uint c);
 public static string Run(string cmd,uint ms){
  var d=CreateDesktopW("vcstest",IntPtr.Zero,IntPtr.Zero,0,0x10000000,IntPtr.Zero); if(d==IntPtr.Zero)return "no desktop "+Marshal.GetLastWin32Error();
  var s=new SI();s.cb=Marshal.SizeOf(typeof(SI));s.desk="WinSta0\\vcstest";PI p;
  if(!CreateProcessW(null,new System.Text.StringBuilder(cmd),IntPtr.Zero,IntPtr.Zero,false,0x08000000,IntPtr.Zero,null,ref s,out p))return "no process "+Marshal.GetLastWin32Error();
  var w=WaitForSingleObject(p.p,ms); if(w!=0)TerminateProcess(p.p,1); CloseDesktop(d); return w==0?"driver ended":"driver timed out";}
}
"@
$out="$PSScriptRoot\hidden.log"; Remove-Item $out -ErrorAction SilentlyContinue
[HD]::Run("powershell -NoProfile -ExecutionPolicy Bypass -Command `"& '$Script' *> '$out'`"",$TimeoutSec*1000)
Get-Process -Name 'GTA6 Tech Studio','Vice City Studio' -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Own\*" } | Stop-Process -Force -Confirm:$false
Get-Content $out -ErrorAction SilentlyContinue
