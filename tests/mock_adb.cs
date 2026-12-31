using System;
using System.IO;
class PreviewTest {
    static int Main(string[] args) {
        Console.OutputEncoding = System.Text.Encoding.UTF8;
        string here = AppDomain.CurrentDomain.BaseDirectory;
        string cmd = string.Join(" ", args);
        string update = Path.Combine(here, "update");
        string tapped = Path.Combine(here, "tapped");
        string titleTapped = Path.Combine(here, "title_tapped");
        string form = Path.Combine(here, "loginform");
        string unknownTap = Path.Combine(here, "unknown_tap");
        string popup = Path.Combine(here, "popup");
        string popupPrechecked = Path.Combine(here, "popup_prechecked");
        string popupTicked = Path.Combine(here, "popup_ticked");
        string popupClosed = Path.Combine(here, "popup_closed");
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
            case "connect 127.0.0.1:15555": Console.WriteLine("connected to 127.0.0.1:15555"); break;
            case "-s 127.0.0.1:15556 get-state":
            case "-s 127.0.0.1:16384 get-state": Console.WriteLine("device"); break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.sdk": Console.WriteLine("28"); break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.release": Console.WriteLine("9"); break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.sdk": Console.WriteLine("35"); break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.release": Console.WriteLine("15"); break;
            case "-s 127.0.0.1:16384 exec-out screencap -p":
                if (File.Exists(Path.Combine(here, "slow"))) {
                    File.WriteAllText(Path.Combine(here, "started"), "");
                    System.Threading.Thread.Sleep(1200);
                }
                string screen;
                if (File.Exists(update) && !File.Exists(tapped))
                    screen = Path.Combine(here, "waiting.png");
                else if (File.Exists(titleTapped))
                {
                    if (File.Exists(form))
                        screen = Path.Combine(here, "waiting.png");
                    else if (File.Exists(popup) && !File.Exists(popupClosed))
                        screen = Path.Combine(here, (File.Exists(popupTicked) || File.Exists(popupPrechecked)) ? "popup_on.png" : "popup_off.png");
                    else
                        screen = Path.Combine(here, "lobby.png");
                }
                else
                    screen = Path.Combine(here, "screen.png");
                using (Stream output = Console.OpenStandardOutput())
                using (Stream data = File.OpenRead(screen)) data.CopyTo(output);
                break;
            case "-s 127.0.0.1:16384 shell monkey -p com.nightfun.xxlwoofia -c android.intent.category.LAUNCHER 1":
                Console.WriteLine("Events injected: 1"); break;
            case "-s 127.0.0.1:16384 shell uiautomator dump /data/local/tmp/maaxxl-ui.xml":
                Console.WriteLine("UI hierchary dumped to: /data/local/tmp/maaxxl-ui.xml"); break;
            case "-s 127.0.0.1:16384 exec-out cat /data/local/tmp/maaxxl-ui.xml":
                if (File.Exists(update) && !File.Exists(tapped))
                    Console.WriteLine("<hierarchy rotation=\"0\"><node text=\"发现新版本，请更新\" class=\"android.widget.FrameLayout\" clickable=\"false\" bounds=\"[0,0][1080,1920]\"><node text=\"确认更新\" class=\"android.widget.Button\" clickable=\"true\" bounds=\"[440,960][640,1040]\" /></node></hierarchy>");
                else if (File.Exists(titleTapped) && File.Exists(form))
                    Console.WriteLine("<hierarchy rotation=\"0\"><node text=\"平台会员登录\" class=\"android.widget.TextView\" clickable=\"false\" bounds=\"[460,790][621,827]\" /><node text=\"访客登录\" class=\"android.widget.TextView\" clickable=\"true\" bounds=\"[100,1000][300,1060]\" /></hierarchy>");
                else
                    Console.WriteLine("<hierarchy rotation=\"0\"></hierarchy>");
                break;
            case "-s 127.0.0.1:16384 shell rm -f /data/local/tmp/maaxxl-ui.xml": break;
            default:
                const string tapPrefix = "-s 127.0.0.1:16384 shell input tap ";
                if (cmd.StartsWith(tapPrefix)) {
                    string coords = cmd.Substring(tapPrefix.Length);
                    if (coords == "540 1000") File.WriteAllText(tapped, coords);
                    else if (coords == "540 1765") File.WriteAllText(titleTapped, coords);
                    else if (coords == "449 1819") File.WriteAllText(popupTicked, coords);
                    else if (coords == "63 1811") File.WriteAllText(popupClosed, coords);
                    else File.WriteAllText(unknownTap, coords);
                    break;
                }
                return 10;
        }
        return 0;
    }
}
