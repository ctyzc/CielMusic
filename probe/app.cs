using System;using System.Drawing;using System.IO;using System.Runtime.InteropServices;using System.Windows.Forms;
class P:Form{
 [DllImport("user32.dll")]static extern IntPtr SendMessage(IntPtr h,int m,IntPtr w,IntPtr l);
 [DllImport("shell32.dll")]static extern int SHGetPropertyStoreForWindow(IntPtr h,ref Guid g,[MarshalAs(UnmanagedType.Interface)]out IStore s);
 [ComImport,Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IStore{
  void GetCount(out uint c);void GetAt(uint i,out Key k);void GetValue(ref Key k,IntPtr v);void SetValue(ref Key k,ref Var v);void Commit();}
 [StructLayout(LayoutKind.Sequential,Pack=4)]struct Key{public Guid f;public uint id;}
 [StructLayout(LayoutKind.Sequential)]struct Var{public ushort t;public ushort a,b,c;public IntPtr p;public IntPtr q;}
 [ComImport,Guid("56FDF342-FD6D-11d0-958A-006097C9A090"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface ITab{void HrInit();void AddTab(IntPtr h);void DeleteTab(IntPtr h);void ActivateTab(IntPtr h);}
 [ComImport,Guid("56FDF344-FD6D-11d0-958A-006097C9A090")]class Tab{}
 [DllImport("user32.dll")]static extern bool ShowWindow(IntPtr h,int c);
 void Prop(uint id,string s){Guid g=new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99");IStore st;Marshal.ThrowExceptionForHR(SHGetPropertyStoreForWindow(Handle,ref g,out st));
  Key k=new Key();k.f=new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3");k.id=id;Var v=new Var();if(s!=""){v.t=31;v.p=Marshal.StringToCoTaskMemUni(s);}st.SetValue(ref k,ref v);st.Commit();}
 P(){Text="Probe";StartPosition=FormStartPosition.Manual;Location=new Point(100,100);Size=new Size(300,200);
  var t=new Timer();t.Interval=100;t.Tick+=(o,e)=>{string f=Path.Combine(Application.StartupPath,"cmd.txt");if(!File.Exists(f))return;string[] c;try{c=File.ReadAllText(f).Trim().Split('|');File.Delete(f);}catch(IOException){return;}
   try{if(c[0]=="icon"){SendMessage(Handle,0x80,(IntPtr)1,new Icon(c[1],32,32).Handle);SendMessage(Handle,0x80,(IntPtr)0,new Icon(c[1],16,16).Handle);}
   if(c[0]=="prop")Prop(uint.Parse(c[1]),c[2]);
   if(c[0]=="readd"){var b=(ITab)new Tab();b.HrInit();b.DeleteTab(Handle);if(c[1]!="0")System.Threading.Thread.Sleep(int.Parse(c[1]));b.AddTab(Handle);}
   if(c[0]=="flip"){Prop(5,"Probe.Moment");if(c[1]!="0")System.Threading.Thread.Sleep(int.Parse(c[1]));Prop(5,"");}
   if(c[0]=="hide"){ShowWindow(Handle,0);if(c[1]!="0")System.Threading.Thread.Sleep(int.Parse(c[1]));ShowWindow(Handle,8);}
   if(c[0]=="again"){RecreateHandle();SendMessage(Handle,0x80,(IntPtr)1,new Icon(c[1],32,32).Handle);}
   if(c[0]=="tab"){ShowInTaskbar=false;ShowInTaskbar=true;}
   }catch(Exception x){File.WriteAllText(Path.Combine(Application.StartupPath,"err.txt"),x.ToString());}};t.Start();}
 [STAThread]static void Main(){Application.Run(new P());}
}
