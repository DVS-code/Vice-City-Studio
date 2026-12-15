using System;using System.Runtime.InteropServices;
public static class Low{
 [ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]class MMDE{}
 [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IEnum{int n();[PreserveSig]int GetDefaultAudioEndpoint(int f,int r,out IDev d);}
 [Guid("D666063F-1587-4E43-81F1-B948E807363F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IDev{[PreserveSig]int Activate(ref Guid i,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}
 [Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IMgr{int a();int b();[PreserveSig]int GetSessionEnumerator(out ISE e);}
 [Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface ISE{[PreserveSig]int GetCount(out int n);[PreserveSig]int GetSession(int i,out IC2 c);}
 [Guid("bfb7ff88-7239-4fc9-8fa2-07c950be9c6d"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IC2{int a();int b();int c();int d();int e();int f();int g();int h();int i();int j();int k();[PreserveSig]int GetProcessId(out uint p);}
 [Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IV{[PreserveSig]int SetMasterVolume(float f,ref Guid g);int b();[PreserveSig]int SetMute(bool m,ref Guid g);[PreserveSig]int GetMute(out bool m);}
 public static int Set(int pid,bool m){int k=0;var e=(IEnum)(object)new MMDE();IDev d;if(e.GetDefaultAudioEndpoint(0,1,out d)!=0)return -1;var g=new Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F");object o;if(d.Activate(ref g,23,IntPtr.Zero,out o)!=0)return -2;ISE s;((IMgr)o).GetSessionEnumerator(out s);int n;s.GetCount(out n);for(int i=0;i<n;i++){IC2 c;if(s.GetSession(i,out c)!=0)continue;uint p;c.GetProcessId(out p);if(p==pid){var z=Guid.Empty;((IV)c).SetMasterVolume(0.001f,ref z);((IV)c).SetMute(false,ref z);k++;}}return k;}
}
