using System;
using System.IO;
class PreviewTest {
    static int Main(string[] args) {
        string here = AppDomain.CurrentDomain.BaseDirectory;
        string cmd = string.Join(" ", args);
        switch (cmd) {
            case "devices -l":
                Console.WriteLine("List of devices attached");
                if (File.Exists(Path.Combine(here, "empty"))) break;
                Console.WriteLine("emulator-5554 offline transport_id:1");
                Console.WriteLine("127.0.0.1:16384 device model:Test_Emulator transport_id:2");
                Console.WriteLine("127.0.0.1:15555 unauthorized transport_id:3");
                Console.WriteLine("127.0.0.1:15556 device model:Android_9 transport_id:4");
                break;
            case "connect 127.0.0.1:16384": Console.WriteLine("connected to 127.0.0.1:16384"); break;
            case "-s 127.0.0.1:15556 get-state":
            case "-s 127.0.0.1:16384 get-state": Console.WriteLine("device"); break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.sdk": Console.WriteLine("28");break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.release": Console.WriteLine("9");break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.sdk": Console.WriteLine("35");break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.release": Console.WriteLine("15");break;
            case "-s 127.0.0.1:16384 exec-out screencap -p":
                if (File.Exists(Path.Combine(here, "slow"))) {
                    File.WriteAllText(Path.Combine(here, "started"), "");
                    System.Threading.Thread.Sleep(1200);
                }
                using (Stream output=Console.OpenStandardOutput())
                using (Stream data=File.OpenRead(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"sample.png")))
                    data.CopyTo(output);
                break;
            default: return 10;
        }
        return 0;
    }
}
