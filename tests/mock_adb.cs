using System;
using System.IO;
class PreviewTest {
    static string ReadText(string path) {
        return File.Exists(path) ? File.ReadAllText(path).Trim() : "";
    }
    static int ReadInt(string path) {
        int value;
        int.TryParse(ReadText(path), out value);
        return value;
    }
    static void RemoveFile(string path) {
        if (File.Exists(path)) File.Delete(path);
    }
    static void ClearMarket(string here) {
        string[] names = new string[] { "market_active", "market_mode", "market_page", "market_mask0", "market_mask1", "market_kind", "market_pending", "market_swipes", "market_taps", "market_swipes_log" };
        for (int i = 0; i < names.Length; i++) RemoveFile(Path.Combine(here, names[i]));
    }
    static string SausageStage(string here) {
        string stage = ReadText(Path.Combine(here, "sausage_stage"));
        return stage == "" ? "lobby" : stage;
    }
    static void SausageTap(string here, string coords) {
        File.AppendAllText(Path.Combine(here, "sausage_taps"), coords + "\n");
        string stage = SausageStage(here);
        string next = "";
        if (stage == "lobby" && coords == "839 706") next = "open";
        else if (stage == "open" && coords == "723 1701") next = "overlay";
        else if (stage == "overlay" && coords == "540 1824") next = "result";
        else if (stage == "result" && coords == "58 1834") next = "closed";
        else if (stage == "closed" && coords == "58 1834") next = "story";
        else if (stage == "story" && coords == "1017 1830") next = "main";
        if (next != "") File.WriteAllText(Path.Combine(here, "sausage_stage"), next);
        else File.WriteAllText(Path.Combine(here, "unknown_tap"), "sausage " + stage + " " + coords);
    }
    static void SausageBack(string here) {
        File.AppendAllText(Path.Combine(here, "sausage_backs"), "4\n");
        if (SausageStage(here) == "main") File.WriteAllText(Path.Combine(here, "sausage_stage"), "lobby");
        else File.WriteAllText(Path.Combine(here, "unknown_tap"), "sausage back " + SausageStage(here));
    }
    static string MarketScreen(string here) {
        string mode = ReadText(Path.Combine(here, "market_mode"));
        if (mode == "panel") {
            string kind = ReadText(Path.Combine(here, "market_kind"));
            if (kind == "") kind = "free";
            return Path.Combine(here, "market-panel-" + kind + ".png");
        }
        if (mode == "reward") return Path.Combine(here, "market-reward.png");
        int page = ReadInt(Path.Combine(here, "market_page"));
        int mask = ReadInt(Path.Combine(here, "market_mask" + page));
        return Path.Combine(here, "market-grid-" + page + "-" + mask + ".png");
    }
    static void MarketTap(string here, string coords) {
        string modePath = Path.Combine(here, "market_mode");
        string mode = ReadText(modePath);
        if (mode == "") mode = "grid";
        if (mode == "grid") {
            if (coords == "56 1818") {
                RemoveFile(Path.Combine(here, "market_active"));
                return;
            }
            int[] xs = new int[] { 126, 341, 555, 770, 978 };
            int[] ys = new int[] { 782, 1059, 1338 };
            string[] parts = coords.Split(' ');
            int x = int.Parse(parts[0]);
            int y = int.Parse(parts[1]);
            int page = ReadInt(Path.Combine(here, "market_page"));
            int col = -1, row = -1;
            for (int i = 0; i < xs.Length; i++) if (Math.Abs(x - xs[i]) <= 12) col = i;
            for (int i = 0; i < ys.Length; i++) if (Math.Abs(y - ys[i]) <= 12) row = i;
            if (row < 0 || col < 0) {
                File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
                return;
            }
            int idx = row * 5 + col;
            int mask = ReadInt(Path.Combine(here, "market_mask" + page));
            if ((mask & (1 << idx)) != 0) return;
            string kind = "";
            if (page == 0 && row == 0) {
                if (col == 0) kind = "free";
                else if (col >= 1 && col <= 4) kind = "diamond";
            } else if (page == 1 && row == 0 && col <= 1) {
                kind = "coin";
            }
            if (kind != "") {
                File.WriteAllText(modePath, "panel");
                File.WriteAllText(Path.Combine(here, "market_kind"), kind);
                File.WriteAllText(Path.Combine(here, "market_pending"), idx.ToString());
            }
            return;
        }
        if (mode == "panel") {
            if (coords == "689 1214") {
                int page = ReadInt(Path.Combine(here, "market_page"));
                int pending = ReadInt(Path.Combine(here, "market_pending"));
                string maskPath = Path.Combine(here, "market_mask" + page);
                int mask = ReadInt(maskPath) | (1 << pending);
                File.WriteAllText(maskPath, mask.ToString());
                File.WriteAllText(modePath, "reward");
            } else if (coords == "389 1217") {
                File.WriteAllText(modePath, "grid");
                RemoveFile(Path.Combine(here, "market_pending"));
            } else {
                File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            }
            return;
        }
        if (mode == "reward") {
            if (coords == "540 1824") {
                File.WriteAllText(modePath, "grid");
                RemoveFile(Path.Combine(here, "market_pending"));
            } else {
                File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            }
            return;
        }
    }
    static string QuestScreen(string here) {
        string state = ReadText(Path.Combine(here, "quest_state"));
        if (state == "") state = "lobby";
        if (state == "chest_popup" || state == "onekey_popup")
            return Path.Combine(here, "quest-popup.png");
        return Path.Combine(here, "quest-" + state.Replace('_', '-') + ".png");
    }
    static void QuestTap(string here, string coords) {
        string statePath = Path.Combine(here, "quest_state");
        string state = ReadText(statePath);
        if (state == "") state = "lobby";
        if (state == "lobby" && coords == "976 590") {
            File.WriteAllText(statePath, "daily_chest");
            return;
        }
        if (state == "daily_chest" && coords == "353 495") {
            File.WriteAllText(statePath, "chest_popup");
            File.WriteAllText(Path.Combine(here, "quest_popup"), "chest");
            return;
        }
        if ((state == "chest_popup" || state == "onekey_popup") && coords == "540 1824") {
            File.WriteAllText(statePath, state == "chest_popup" ? "daily_row" : "daily_plain");
            RemoveFile(Path.Combine(here, "quest_popup"));
            return;
        }
        if (state == "daily_row" && coords == "540 1816") {
            File.WriteAllText(statePath, "onekey_popup");
            File.WriteAllText(Path.Combine(here, "quest_popup"), "onekey");
            return;
        }
        if (state == "daily_plain" && coords == "62 1818") {
            RemoveFile(Path.Combine(here, "quest_active"));
            RemoveFile(statePath);
            File.WriteAllText(Path.Combine(here, "quest_returned"), "");
            return;
        }
        File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
    }
    static void ClearWork(string here) {
        string[] names = new string[] { "work_active", "work_mode", "work_taps" };
        for (int i = 0; i < names.Length; i++) RemoveFile(Path.Combine(here, names[i]));
    }
    static string WorkScreen(string here) {
        string mode = ReadText(Path.Combine(here, "work_mode"));
        if (mode == "popup") return Path.Combine(here, "work-popup.png");
        if (mode == "panel") return Path.Combine(here, "work-panel.png");
        if (mode == "running") return Path.Combine(here, "work-running.png");
        return Path.Combine(here, "work-page.png");
    }
    static void WorkTap(string here, string coords) {
        string modePath = Path.Combine(here, "work_mode");
        string mode = ReadText(modePath);
        if (mode == "") mode = "page";
        if (mode == "page") {
            if (Near(coords, "678 1817", 4)) { File.WriteAllText(modePath, "popup"); return; }
            if (Near(coords, "399 1817", 4)) { File.WriteAllText(modePath, "panel"); return; }
            if (Near(coords, "44 1820", 4)) { RemoveFile(Path.Combine(here, "work_active")); return; }
            File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            return;
        }
        if (mode == "popup") {
            if (Near(coords, "540 1650", 4)) { File.WriteAllText(modePath, "page"); return; }
            File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            return;
        }
        if (mode == "panel") {
            if (Near(coords, "689 1553", 4)) { File.WriteAllText(modePath, "running"); return; }
            File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            return;
        }
        if (mode == "running") {
            if (Near(coords, "44 1820", 4)) { RemoveFile(Path.Combine(here, "work_active")); return; }
            File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
            return;
        }
        File.WriteAllText(Path.Combine(here, "unknown_tap"), coords);
    }
    static string GuildStage(string here) {
        string stage = ReadText(Path.Combine(here, "guild_stage"));
        return stage == "" ? "lobby" : stage;
    }
    static string GuildScreen(string here) {
        string stage = GuildStage(here);
        if (stage == "lobby") return Path.Combine(here, "guild-home.png");
        if (stage == "receipt") return Path.Combine(here, "guild-receipt.png");
        if (stage == "hall") return Path.Combine(here, "guild-lobby.png");
        if (stage == "quests") return Path.Combine(here, "guild-quests-claim.png");
        if (stage == "popup") return Path.Combine(here, "guild-popup.png");
        if (stage == "claimed") return Path.Combine(here, "guild-quests-claimed.png");
        if (stage == "blocked") return Path.Combine(here, "guild-home.png");
        return Path.Combine(here, "guild-home.png");
    }
    static void GuildTap(string here, string coords) {
        File.AppendAllText(Path.Combine(here, "guild_taps"), coords + "\n");
        string stagePath = Path.Combine(here, "guild_stage");
        string stage = GuildStage(here);
        if (stage == "blocked") return;
        if (stage == "lobby" && Near(coords, "171 1617", 2)) { File.WriteAllText(stagePath, "receipt"); return; }
        if (stage == "receipt" && Near(coords, "539 1233", 2)) { File.WriteAllText(stagePath, "hall"); return; }
        if (stage == "hall" && Near(coords, "777 449", 2)) { File.WriteAllText(stagePath, "quests"); return; }
        if (stage == "quests" && Near(coords, "539 1817", 2)) { File.WriteAllText(stagePath, "popup"); return; }
        if (stage == "popup" && Near(coords, "543 1352", 2)) { File.WriteAllText(stagePath, "claimed"); return; }
        if (stage == "claimed" && Near(coords, "1020 1817", 2)) {
            RemoveFile(Path.Combine(here, "guild_active"));
            RemoveFile(stagePath);
            return;
        }
        File.WriteAllText(Path.Combine(here, "unknown_tap"), "guild " + stage + " " + coords);
    }
    static bool Near(string coords, string target, int tol) {
        string[] a = coords.Split(' ');
        string[] b = target.Split(' ');
        int x1, y1, x2, y2;
        if (a.Length != 2 || b.Length != 2) return false;
        if (!int.TryParse(a[0], out x1) || !int.TryParse(a[1], out y1)) return false;
        if (!int.TryParse(b[0], out x2) || !int.TryParse(b[1], out y2)) return false;
        return Math.Abs(x1 - x2) <= tol && Math.Abs(y1 - y2) <= tol;
    }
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
        string marketActive = Path.Combine(here, "market_active");
        string sausageActive = Path.Combine(here, "sausage_active");
        string questActive = Path.Combine(here, "quest_active");
        string workActive = Path.Combine(here, "work_active");
        string guildActive = Path.Combine(here, "guild_active");
        string petStage = Path.Combine(here, "pet_stage");
        string storyFrames = Path.Combine(here, "story_frames");
        if (cmd.Contains("force-stop")) {
            File.AppendAllText(Path.Combine(here, "stop_requests"), cmd + Environment.NewLine);
            return cmd == "-t 2 shell am force-stop --user 0 com.nightfun.xxlwoofia" ? 0 : 10;
        }
        switch (cmd) {
            case "devices -l":
                Console.WriteLine("List of devices attached");
                if (File.Exists(Path.Combine(here, "empty"))) break;
                Console.WriteLine("emulator-5554 offline transport_id:1");
                if (!File.Exists(Path.Combine(here, "disconnected")))
                    Console.WriteLine("127.0.0.1:16384 device model:Test_Emulator transport_id:" +
                        (File.Exists(Path.Combine(here, "replaced")) ? "99" : "2"));
                Console.WriteLine("127.0.0.1:15555 unauthorized transport_id:3");
                Console.WriteLine("127.0.0.1:15556 device model:Android_9 transport_id:4");
                break;
            case "connect 127.0.0.1:16384": Console.WriteLine("connected to 127.0.0.1:16384"); break;
            case "connect 127.0.0.1:15555": Console.WriteLine("connected to 127.0.0.1:15555"); break;
            case "-s 127.0.0.1:16384 shell am get-current-user":
            case "-s 127.0.0.1:15556 shell am get-current-user":
                Console.WriteLine("0"); break;
            case "-s 127.0.0.1:16384 shell pm list packages --user 0":
            case "-s 127.0.0.1:15556 shell pm list packages --user 0":
                if (File.Exists(Path.Combine(here, "no_supported_app"))) break;
                Console.WriteLine("package:com.nightfun.xxlwoofia");
                if (File.Exists(Path.Combine(here, "two_apps")))
                    Console.WriteLine("package:com.nightfun.xxl.offline");
                if (File.Exists(Path.Combine(here, "global_app")))
                    Console.WriteLine("package:com.megagames.xxlwoofia");
                break;
            case "-s 127.0.0.1:16384 shell dumpsys activity activities":
                Console.WriteLine("topResumedActivity=ActivityRecord{ab u0 com.nightfun.xxlwoofia/.Main t1}");
                break;
            case "-s 127.0.0.1:15556 get-state":
            case "-s 127.0.0.1:16384 get-state": Console.WriteLine("device"); break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.sdk": Console.WriteLine("28"); break;
            case "-s 127.0.0.1:15556 shell getprop ro.build.version.release": Console.WriteLine("9"); break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.sdk": Console.WriteLine("35"); break;
            case "-s 127.0.0.1:16384 shell getprop ro.build.version.release": Console.WriteLine("15"); break;
            case "-s 127.0.0.1:16384 exec-out screencap -p":
                string hold = Path.Combine(here, "hold_capture");
                if (File.Exists(hold)) {
                    File.WriteAllText(Path.Combine(here, "capture_started"), "");
                    for (int i = 0; i < 300 && File.Exists(hold); ++i)
                        System.Threading.Thread.Sleep(20);
                }
                if (File.Exists(Path.Combine(here, "slow"))) {
                    File.WriteAllText(Path.Combine(here, "started"), "");
                    System.Threading.Thread.Sleep(1200);
                }
                string screen;
                if (File.Exists(storyFrames)) {
                    string counter = Path.Combine(here, "story_index");
                    int number = ReadInt(counter);
                    string[] names = File.ReadAllLines(storyFrames);
                    string name = names[Math.Min(number / 2, names.Length - 1)];
                    File.WriteAllText(counter, (number + 1).ToString());
                    screen = Path.Combine(here, "story-" + name + ".png");
                }
                else if (File.Exists(petStage))
                    screen = Path.Combine(here, "pet-" + ReadText(petStage) + ".png");
                else if (File.Exists(guildActive))
                    screen = GuildScreen(here);
                else if (File.Exists(sausageActive))
                    screen = Path.Combine(here, "sausage-" + SausageStage(here) + ".png");
                else if (File.Exists(questActive))
                    screen = QuestScreen(here);
                else if (File.Exists(Path.Combine(here, "quest_returned")))
                    screen = Path.Combine(here, "quest-lobby.png");
                else if (File.Exists(marketActive))
                    screen = MarketScreen(here);
                else if (File.Exists(workActive))
                    screen = WorkScreen(here);
                else if (File.Exists(update) && !File.Exists(tapped))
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
            case "-s 127.0.0.1:16384 shell monkey -p com.nightfun.xxl.offline -c android.intent.category.LAUNCHER 1":
                File.AppendAllText(Path.Combine(here, "selected_launches"), "offline");
                Console.WriteLine("No activities found"); break;
            case "-s 127.0.0.1:16384 shell monkey -p com.nightfun.xxlwoofia -c android.intent.category.LAUNCHER 1":
                if (File.Exists(Path.Combine(here, "two_apps")))
                    File.AppendAllText(Path.Combine(here, "selected_launches"), "official");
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
                    if (File.Exists(storyFrames)) {
                        string[] names = File.ReadAllLines(storyFrames);
                        int index = (ReadInt(Path.Combine(here, "story_index")) - 1) / 2;
                        File.AppendAllText(Path.Combine(here, "story_taps"),
                            names[Math.Min(index, names.Length - 1)] + " " + coords + "\n");
                        return 0;
                    }
                    string route = Path.Combine(here, "info_route");
                    if (File.Exists(route)) {
                        string stepFile = Path.Combine(here, "info_step");
                        int i = ReadInt(stepFile);
                        string[] taps = File.ReadAllLines(route);
                        string[] step = i < taps.Length ? taps[i].Split(' ') : new string[0];
                        if (step.Length != 4 || !Near(coords, step[0] + " " + step[1], int.Parse(step[2]))) {
                            File.WriteAllText(unknownTap, "recognition " + i + " " + coords);
                            return 10;
                        }
                        File.Copy(Path.Combine(here, Path.GetFileName(step[3]) + ".png"),
                                  Path.Combine(here, "screen.png"), true);
                        File.WriteAllText(stepFile, (i + 1).ToString());
                        return 0;
                    }
                    if (File.Exists(petStage)) {
                        string stage = ReadText(petStage);
                        File.AppendAllText(Path.Combine(here, "pet_taps"), stage + " " + coords + "\n");
                        if (stage == "home" && Near(coords,"120 1192",5))
                            File.WriteAllText(petStage,"gold");
                        else if (stage == "gold" && Near(coords,"452 1211",3))
                            File.WriteAllText(petStage,"overlay");
                        else if (stage == "overlay" && Near(coords,"360 913",5))
                            File.WriteAllText(petStage,"gray");
                        else if (stage == "gray" && Near(coords,"35 1212",7))
                            File.WriteAllText(petStage,"returned");
                        else {
                            File.WriteAllText(Path.Combine(here,"unknown_tap"),"pet " + stage + " " + coords);
                            return 10;
                        }
                        return 0;
                    }
                    if (File.Exists(guildActive)) {
                        if (GuildStage(here) == "blocked" && !Near(coords, "171 1617", 2)) {
                            // 公会在离线版入口无响应时会跳过并继续队列；其它任务的首次点击视为离开公会等待态。
                            RemoveFile(guildActive);
                            RemoveFile(Path.Combine(here, "guild_stage"));
                        } else {
                            GuildTap(here, coords);
                            break;
                        }
                    }
                    if (File.Exists(sausageActive)) {
                        SausageTap(here, coords);
                        break;
                    }
                    if (File.Exists(questActive)) {
                        File.AppendAllText(Path.Combine(here, "quest_taps"), coords + "\n");
                        QuestTap(here, coords);
                        break;
                    }
                    if (Near(coords, "989 747", 4) && !File.Exists(marketActive) && !File.Exists(workActive)) {
                        ClearWork(here);
                        File.WriteAllText(workActive, "");
                        File.AppendAllText(Path.Combine(here, "work_taps"), coords + "\n");
                        break;
                    }
                    if (File.Exists(workActive)) {
                        File.AppendAllText(Path.Combine(here, "work_taps"), coords + "\n");
                        WorkTap(here, coords);
                        break;
                    }
                    if ((coords == "167 1485" || coords == "111 990") && !File.Exists(marketActive)) {
                        ClearMarket(here);
                        RemoveFile(Path.Combine(here, "quest_returned"));
                        File.WriteAllText(Path.Combine(here, "market_mask0"), "0");
                        File.WriteAllText(Path.Combine(here, "market_mask1"), "0");
                        File.WriteAllText(marketActive, "");
                        break;
                    }
                    if (File.Exists(marketActive)) {
                        File.AppendAllText(Path.Combine(here, "market_taps"), coords + "\n");
                        MarketTap(here, coords);
                        break;
                    }
                    if (coords == "540 1000") File.WriteAllText(tapped, coords);
                    else if (coords == "540 1765") File.WriteAllText(titleTapped, coords);
                    else if (coords == "450 1820") File.WriteAllText(popupTicked, coords);
                    else if (coords == "63 1811") File.WriteAllText(popupClosed, coords);
                    else File.WriteAllText(unknownTap, coords);
                    break;
                }
                const string swipePrefix = "-s 127.0.0.1:16384 shell input swipe ";
                if (cmd.StartsWith(swipePrefix)) {
                    string rest = cmd.Substring(swipePrefix.Length);
                    if (File.Exists(marketActive)) {
                        File.AppendAllText(Path.Combine(here, "market_swipes_log"), rest + "\n");
                        int sw = ReadInt(Path.Combine(here, "market_swipes")) + 1;
                        File.WriteAllText(Path.Combine(here, "market_swipes"), sw.ToString());
                        if (sw == 1) File.WriteAllText(Path.Combine(here, "market_page"), "1");
                        break;
                    }
                    File.WriteAllText(unknownTap, "swipe " + rest);
                    break;
                }
                const string keyPrefix = "-s 127.0.0.1:16384 shell input keyevent ";
                if (cmd.StartsWith(keyPrefix)) {
                    if (File.Exists(sausageActive)) {
                        SausageBack(here);
                        break;
                    }
                    File.WriteAllText(unknownTap, "key " + cmd.Substring(keyPrefix.Length));
                    break;
                }
                return 10;
        }
        return 0;
    }
}
