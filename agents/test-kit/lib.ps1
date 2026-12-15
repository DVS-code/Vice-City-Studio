# Window helpers for app-run.ps1. Use them ONLY inside hidden.ps1's hidden desktop, never on the user's desktop.
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public class LB{[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr d,uint f);[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int cx,int cy,uint f);[DllImport("user32.dll")]public static extern bool ShowWindow(IntPtr h,int c);public struct R{public int L,T,Ri,B;}}'
$AE=[System.Windows.Automation.AutomationElement]
function Start-App($exe,$argline=''){
  $i=New-Object Diagnostics.ProcessStartInfo $exe,$argline;$i.UseShellExecute=$false;$script:P=[Diagnostics.Process]::Start($i)
  for($n=0;$n -lt 30;$n++){Start-Sleep 1;$w=$AE::RootElement.FindAll('Children',[System.Windows.Automation.Condition]::TrueCondition)|?{$_.Current.ClassName -eq 'WinUIDesktopWin32WindowClass' -and $_.Current.ProcessId -eq $P.Id}
    if($w){$script:H=[IntPtr]@($w)[0].Current.NativeWindowHandle;if(@(Find-El 'Mod Manager').Count){break}}}
  [LB]::ShowWindow($H,4)|Out-Null;[LB]::SetWindowPos($H,[IntPtr]::Zero,0,0,1600,900,0x14)|Out-Null;"window $H pid $($P.Id)"}
function Find-El($name,$type=$null){$r=$AE::FromHandle($H);$c=New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty,$name)
  $r.FindAll('Descendants',$c)|?{!$type -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$type"}}
function Press($name,$wait=2,$index=0){$k=0;foreach($e in @(Find-El $name)){foreach($pat in 'SelectionItemPattern','InvokePattern','TogglePattern','ExpandCollapsePattern'){$o=$null
    if($e.TryGetCurrentPattern((([type]"System.Windows.Automation.$pat")::Pattern),[ref]$o)){if($k++ -lt $index){break}
      switch($pat){'SelectionItemPattern'{$o.Select()}'InvokePattern'{$o.Invoke()}'TogglePattern'{$o.Toggle()}'ExpandCollapsePattern'{$o.Expand()}};Start-Sleep $wait;"pressed $name";return}}};"NOT FOUND $name"}
function Texts($max=60){$r=$AE::FromHandle($H);$c=New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty,[System.Windows.Automation.ControlType]::Text)
  ($r.FindAll('Descendants',$c)|select -First $max|%{$_.Current.Name}) -join ' | '}
function Shot($name){$r=New-Object LB+R;[LB]::GetWindowRect($H,[ref]$r)|Out-Null;$b=New-Object Drawing.Bitmap ($r.Ri-$r.L),($r.B-$r.T);$g=[Drawing.Graphics]::FromImage($b);$d=$g.GetHdc();$k=[LB]::PrintWindow($H,$d,2);$g.ReleaseHdc($d);$dir=$(if($global:ShotDir){$global:ShotDir}else{$PSScriptRoot});$b.Save("$dir\$name.png");"shot $name $k $($b.Width)x$($b.Height)"}
function SetText($name,$text){$e=@(Find-El $name 'Edit')[0];if(!$e){"NO EDIT $name";return};$e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($text);Start-Sleep 1;"set $name"}
function Has($t){$all=Texts 4000;if($all -like "*$t*"){"OK   $t"}else{"MISS $t"}}
