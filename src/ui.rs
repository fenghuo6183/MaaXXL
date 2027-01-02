//! Win32 UI: top tabs, task rail, task settings and a running log.
//! Workers receive a copy of the selected device and return data over a channel.
#[cfg(not(target_arch = "x86_64"))]
compile_error!("MaaXXL requires a Windows x64 target.");

use maa_xxl::adb::{find_adb, Adb, Device, Program, Transport, Version, MIN_API};
use maa_xxl::guild::{self, GuildOutcome};
use maa_xxl::login::{self, LoginOutcome};
use maa_xxl::market::{self, MarketOptions, MarketOutcome};
use maa_xxl::mumu_capture::{self, CaptureConfig};
use maa_xxl::pet::{self, Settlement};
use maa_xxl::ports::{self, Discovery};
use maa_xxl::profiles::{self, AppTransport, GameApp};
use maa_xxl::quest::{self, QuestOutcome};
use maa_xxl::sausage::{self, SausageOutcome};
use maa_xxl::sortie::{
    self, SortieMode, SortieOutcome, SortieSettings, StoryDifficulty, StoryTarget,
};
use maa_xxl::summon::{self, SummonOutcome, SummonStatus};
use maa_xxl::work::{self, WorkOutcome};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap, VecDeque},
    mem,
    path::PathBuf,
    ptr,
    sync::atomic::{AtomicU8, Ordering},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Instant,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM},
        Graphics::{
            Gdi::*,
            GdiPlus::{
                CompositingQualityHighQuality, FillModeWinding, GdipAddPathArc, GdipAddPathLine,
                GdipClosePathFigure, GdipCreateBitmapFromFile, GdipCreateFromHDC, GdipCreatePath,
                GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics,
                GdipDeletePath, GdipDeletePen, GdipDisposeImage, GdipDrawArc, GdipDrawImageRect,
                GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipGetImageHeight, GdipGetImageWidth,
                GdipScaleWorldTransform, GdipSetCompositingQuality, GdipSetPageUnit,
                GdipSetPenEndCap, GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetPixelOffsetMode,
                GdipSetSmoothingMode, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
                LineCapRound, LineJoinRound, MatrixOrderPrepend, PixelOffsetModeHighQuality,
                SmoothingModeAntiAlias, UnitPixel,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime},
        UI::{
            Controls::Dialogs::{
                GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
                OFN_PATHMUSTEXIST, OPENFILENAMEW,
            },
            Controls::{
                GetComboBoxInfo, COMBOBOXINFO, DRAWITEMSTRUCT, MEASUREITEMSTRUCT, WM_MOUSELEAVE,
            },
            HiDpi::{
                GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwareness,
                SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::{
                EnableWindow, GetFocus, GetKeyState, IsWindowEnabled, ReleaseCapture, SetFocus,
                TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN, VK_SHIFT,
                VK_TAB,
            },
            WindowsAndMessaging::*,
        },
    },
};

const PATH: usize = 100;
const PORT: usize = 101;
const CONNECT: usize = 102;
const REFRESH: usize = 103;
const DIAGNOSE: usize = 104;
const CLEAR: usize = 106;
const DEVICES: usize = 108;
const LOG: usize = 109;
const BROWSE: usize = 111;
const HEADER: usize = 112;
const PATH_LABEL: usize = 114;
const PORT_LABEL: usize = 115;
const REPORT_TITLE: usize = 127;
const LOGIN: usize = 128;
const TAB_DAILY: usize = 129;
const TAB_SETTINGS: usize = 131;
const TAB_BATTLE: usize = 171;
const TAB_TOOLS: usize = 172;
const QUICK_PET: usize = 193;
const QUICK_STORY: usize = 194;
const QUICK_STOP: usize = 195;
const QUICK_ACTIONS: [usize; 3] = [QUICK_PET, QUICK_STORY, QUICK_STOP];
const BATTLE_TITLE: usize = 173;
const BATTLE_HINT: usize = 174;
const BATTLE_DETAIL: usize = 175;
const PAGE_DAILY: u8 = 0;
const PAGE_BATTLE: u8 = 1;
const PAGE_TOOLS: u8 = 2;
const PAGE_SETTINGS: u8 = 3;
const TABS: [usize; 4] = [TAB_DAILY, TAB_BATTLE, TAB_TOOLS, TAB_SETTINGS];
const CHECK_LOGIN: usize = 132;
const CHECK_GUILD: usize = 133;
const CHECK_PET: usize = 134;
const CHECK_SORTIE: usize = 135;
const CHECK_WORK: usize = 136;
const CHECK_SUMMON: usize = 137;
const CHECK_QUEST: usize = 138;
const CHECK_MARKET: usize = 139;
const CHECK_SAUSAGE: usize = 170;
const CHECK_UPDATE: usize = 190;
const UPDATE_ROLES: usize = 191;
const UPDATE_BAG: usize = 192;
const UPDATE_INDEX: usize = 9;
const UPDATE_OPTIONS: [usize; 2] = [UPDATE_ROLES, UPDATE_BAG];
const OPT_SILVER_20: usize = 116;
const OPT_SILVER_50: usize = 117;
const OPT_GOLD_20: usize = 118;
const OPT_GOLD_50: usize = 119;
const OPT_COIN_SILVER: usize = 120;
const OPT_COIN_GOLD: usize = 121;
const MARKET_OPTION_IDS: [usize; 6] = [
    OPT_SILVER_20,
    OPT_SILVER_50,
    OPT_GOLD_20,
    OPT_GOLD_50,
    OPT_COIN_SILVER,
    OPT_COIN_GOLD,
];
const ALL: usize = 140;
const NONE: usize = 141;
const DONE_LABEL: usize = 142;
const DEV_EMPTY: usize = 153;
const TASKS_TITLE: usize = 143;
const PANEL_TITLE: usize = 145;
const PANEL_DESC: usize = 146;
const DEV_LABEL: usize = 147;
const SETTINGS_TITLE: usize = 148;
const SETTINGS_HELP_TITLE: usize = 150;
const SETTINGS_HELP: usize = 151;
const DETAIL_BODY: usize = 152;
const SORTIE_MODE_STORY: usize = 160;
const SORTIE_MODE_SIDE: usize = 161;
const SORTIE_MODE_ACTIVITY: usize = 162;
const SORTIE_MODE_CHALLENGE: usize = 163;
const SORTIE_ACTION: usize = 164;
const SORTIE_MODE_CONTROLS: [usize; 4] = [
    SORTIE_MODE_STORY,
    SORTIE_MODE_SIDE,
    SORTIE_MODE_ACTIVITY,
    SORTIE_MODE_CHALLENGE,
];
const SORTIE_DIFF_NORMAL: usize = 165;
const SORTIE_DIFF_HARD: usize = 166;
const SORTIE_TARGET_CAPTION: usize = 167;
const SORTIE_CHAPTER: usize = 168;
const SORTIE_STAGE: usize = 169;
const SORTIE_DIFF_CONTROLS: [usize; 2] = [SORTIE_DIFF_NORMAL, SORTIE_DIFF_HARD];
const SORTIE_TARGET_CONTROLS: [usize; 3] = [SORTIE_TARGET_CAPTION, SORTIE_CHAPTER, SORTIE_STAGE];
const WALLPAPER_LABEL: usize = 300;
const WALLPAPER_PATH: usize = 301;
const WALLPAPER_BROWSE: usize = 302;
const WALLPAPER_CLEAR: usize = 303;
const OPACITY_LABEL: usize = 215;
const OPACITY_OPAQUE: usize = 216;
const OPACITY_LIGHT: usize = 217;
const OPACITY_MEDIUM: usize = 218;
const OPACITY_HIGH: usize = 219;
const OPACITY_BUTTONS: [usize; 4] = [OPACITY_OPAQUE, OPACITY_LIGHT, OPACITY_MEDIUM, OPACITY_HIGH];
const OPACITY_LEVELS: [u8; 4] = [0, 25, 50, 75];
const DEFAULT_UI_TRANSPARENCY: u8 = 50;
static UI_TRANSPARENCY: AtomicU8 = AtomicU8::new(DEFAULT_UI_TRANSPARENCY);
const RUN_STATUS: usize = 304;
// One tab stop per task. Keep the check and its pointer target separate from the name.
const TASK_CHECK_WIDTH: i32 = 40;
const WM_VIEW_TASK: u32 = WM_APP + 1;
const PORT_PREFIX: &str = "127.0.0.1:";
const FIELD_PAD: i32 = 12;
const PORT_ROW: i32 = 32;
const DEVICE_ROW: i32 = 42;
const DEVICE_PAD: i32 = 3;
const NAV_CONNECTION: usize = 314;
const NAV_WALLPAPER: usize = 315;
const NAV_HELP: usize = 316;
const NAV_TITLE: usize = 317;
const CONNECTION_STATUS: usize = 318;
const WALLPAPER_TITLE: usize = 319;
const SETTINGS_NAV: [usize; 4] = [NAV_CONNECTION, NAV_WALLPAPER, NAV_UPDATES, NAV_HELP];
const AUTO_DETECT: usize = 320;
const INSTANCE: usize = 325;
const APPLICATION: usize = 326;
const ROLE: usize = 327;
const APP_LABEL: usize = 328;
const ROLE_LABEL: usize = 329;
const ADD_TASK: usize = 330;
const TASK_SCROLL: usize = 331;
const REMOVE_TASK: usize = 332;
const CONTROL_LIMIT: usize = 620;
const NO_TASK: usize = COUNT;
fn tab_id(page: u8) -> usize {
    match page {
        PAGE_DAILY => TAB_DAILY,
        PAGE_BATTLE => TAB_BATTLE,
        PAGE_TOOLS => TAB_TOOLS,
        _ => TAB_SETTINGS,
    }
}
use completion::{Completion, ShutdownCountdown};

thread_local! {
    // While SetWindowTextW is running, static controls may ask for their colors
    // synchronously; do not rebuild the whole scene from inside that call.
static SETTING_TEXT: Cell<u32> = const { Cell::new(0) };
static LAYOUT_BUSY: Cell<u32> = const { Cell::new(0) };
}

mod completion;
mod daily_config;
mod settings_scroll;
use settings_scroll::*;
mod daily_list;
use daily_config::*;
use maa_xxl::user_info::ScanOptions;
mod startup;
mod targets;
mod user_info;
use user_info::*;
mod update_page;
use update_page::*;
const BASE_CONTROLS: [usize; 10] = [
    CHECK_LOGIN,
    CHECK_GUILD,
    CHECK_PET,
    CHECK_SORTIE,
    CHECK_WORK,
    CHECK_SUMMON,
    CHECK_QUEST,
    CHECK_MARKET,
    CHECK_SAUSAGE,
    CHECK_UPDATE,
];

const TASK_CONTROLS: [usize; COUNT] = {
    let mut ids = [0; COUNT];
    let mut i = 0;
    while i < COUNT {
        ids[i] = if i < BASE_CONTROLS.len() {
            BASE_CONTROLS[i]
        } else {
            400 + i - BASE_CONTROLS.len()
        };
        i += 1;
    }
    ids
};
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;
const EM_SETSEL_RAW: u32 = 0x00B1;
const EM_SCROLLCARET_RAW: u32 = 0x00B7;
const LOG_LIMIT: usize = 240;
// Static control styles (not exported by WindowsAndMessaging).
const SS_NOPREFIX: u32 = 0x0080;
const TIMER: usize = 1;
const BS_OWNERDRAW_RAW: u32 = 0x000B;
const EM_SETMARGINS_RAW: u32 = 0x00D3;
const EC_LEFTMARGIN: u32 = 0x0001;
const EC_RIGHTMARGIN: u32 = 0x0002;
const ODT_LISTBOX_RAW: u32 = 2;
const ODT_COMBOBOX_RAW: u32 = 3;
const ODS_SELECTED_RAW: u32 = 0x0001;
const ODS_DISABLED_RAW: u32 = 0x0004;
const WM_DPICHANGED_RAW: u32 = 0x02E0;

// Quiet MAA v2 palette (RGB tokens from docs/design/quiet-maa/tokens.json).
// Form fields stay solid so wallpaper never competes with editable text.
const BG: u32 = rgb(246, 247, 251);
const CARD: u32 = rgb(255, 255, 255);
const INK: u32 = rgb(27, 36, 51);
const INK_2: u32 = rgb(73, 81, 103);
const MUTED: u32 = rgb(89, 102, 120);
const FAINT: u32 = rgb(130, 144, 164);
const ACCENT: u32 = rgb(82, 96, 178);
const ACCENT_DARK: u32 = rgb(68, 81, 161);
const ACCENT_DEEP: u32 = rgb(60, 72, 155);
const ACCENT_SOFT: u32 = rgb(234, 237, 252);
const ACCENT_LINE: u32 = rgb(195, 201, 238);
const BORDER: u32 = rgb(220, 225, 232);
const PORT_BORDER: u32 = rgb(197, 206, 218);
const PILL_BG: u32 = rgb(232, 236, 241);
const DISABLED_TEXT: u32 = rgb(154, 168, 186);
const WARN: u32 = rgb(138, 83, 0);
const WARN_DOT: u32 = rgb(208, 138, 22);
const WARN_SOFT: u32 = rgb(255, 244, 223);
// MaaXXL Studio surface tokens: soft atmospheric background, crisp hairlines
// and a single indigo accent shared by every interactive element.
const BG_TOP: u32 = rgb(243, 245, 252);
const BG_BOTTOM: u32 = rgb(232, 237, 247);
const GLOW_A: u32 = rgb(116, 130, 228);
const GLOW_B: u32 = rgb(118, 196, 226);
const INNER_BG: u32 = rgb(247, 249, 253);
const HAIRLINE: u32 = rgb(228, 233, 242);
const SHADOW: u32 = rgb(28, 40, 74);
const ACCENT_HOVER: u32 = rgb(90, 104, 190);
const ACCENT_PRESSED: u32 = rgb(58, 70, 152);
// Glass surface alphas for each UI transparency level (0, 25, 50, 75 percent).
// The wallpaper is veiled first, then cards and option fills blend over it.
#[derive(Clone, Copy)]
struct Glass {
    veil: u8,
    bar: u8,
    card: u8,
    border: u8,
    #[allow(dead_code)]
    option: u8,
    #[allow(dead_code)]
    soft: u8,
}

fn glass(transparency: u8) -> Glass {
    match transparency {
        0 => Glass {
            veil: 255,
            bar: 255,
            card: 255,
            border: 255,
            option: 255,
            soft: 255,
        },
        25 => Glass {
            veil: 208,
            bar: 240,
            card: 150,
            border: 235,
            option: 110,
            soft: 180,
        },
        50 => Glass {
            veil: 165,
            bar: 215,
            card: 105,
            border: 200,
            option: 70,
            soft: 150,
        },
        _ => Glass {
            veil: 125,
            bar: 185,
            card: 75,
            border: 170,
            option: 50,
            soft: 115,
        },
    }
}

fn opacity_from_control(id: usize) -> Option<u8> {
    match id {
        OPACITY_OPAQUE => Some(0),
        OPACITY_LIGHT => Some(25),
        OPACITY_MEDIUM => Some(50),
        OPACITY_HIGH => Some(75),
        _ => None,
    }
}

fn opacity_name(level: u8) -> String {
    if level == 0 {
        "不透明".into()
    } else {
        format!("{level}%")
    }
}

fn opacity_label(level: u8) -> String {
    format!("UI 透明度 · 当前 {}", opacity_name(level))
}

const STARTUP_DESC: &str = "配置启动客户端、连接、触控与 MuMu；修改自动保存。";
const MARKET_DESC: &str = "进入每日市集，自动领取带 FREE 标识的免费商品，并按下方勾选尝试购买打折或金币出售的金、银酒铃；每次购买只买 1 件，默认不勾选任何付费项。购买前会在购买面板复核币种与按钮，无法确认结果时立即停止并提示人工核对。";
const SUMMON_NOTE: &str = "卡池：只执行底部已选中的「常驻召唤」卡池，未选中即停止。\r\n免费次数：只有单抽按钮显示 Free（免费）时才点击 1 次；显示铃铛价格视为今日免费次数已用，本次不进行召唤。\r\n揭示与结果：免费单抽后若出现揭示画面，只点击一次继续；结果画面只关闭一次，不重复召唤。\r\n恢复与停止：若检测到上次中断留下的揭示或结果画面，会先关闭收尾并确认单抽恢复铃铛价格；局面无法确认或画面不符即报错停止，不会消耗付费铃铛。";
const MARKET_NOTE: &str = "免费商品：带 FREE 标识且未售完的直接领取 1 件。\r\n付费铃铛：只购买下方已勾选的类别，每类至多 1 件；默认全部不勾选。\r\n打折铃铛使用钻石（彩色宝石）支付；金币铃铛使用金币支付。\r\n每次购买只买 1 件，不会点击数量加号；面板校验不符会取消并跳过。";
const QUEST_DESC: &str = "进入每日任务页面，先检查并领取进度 20 的绿色宝箱（20 体力），再点击一次“一键领取”，最后返回游戏大厅；只领取进度 20 体力宝箱与“一键领取”，不点击任务行的“前往”或单个“领取”。";
const QUEST_NOTE: &str = "执行方式：只领取进度 20 宝箱（20 体力）与“一键领取”，不点击“前往”或其他任务行。\r\n进度 20 宝箱已领取时会跳过；尚未解锁时先执行“一键领取”，解锁后再领取一次。\r\n每次点击前都会重新识别画面与按钮位置，不按固定坐标盲点。\r\n若点击后未识别到奖励弹层、任务仍显示可领取或宝箱状态无法确认，会立即停止并报错，不会重复点击。\r\n完成后返回并停在游戏大厅；随后运行出击即可使用领取到的体力。";
const WORK_NOTE: &str = "操作顺序：先识别并点击「一键领取」领取已完成打工的奖励，关闭奖励弹窗；再识别并点击「一键打工」，在弹出的确认面板中提交，最后返回游戏大厅。\r\n按钮不可用时自动跳过对应步骤；点击后未出现预期弹窗、面板或确认结果时会立即停止并提示人工核对，不会重复点击。";
const SAUSAGE_DESC: &str = "从游戏大厅右侧进入香肠伯页面，在活动开放且今日未领取时点击“掷骰拼一波”免费领取一次体力（+20~180），核对领奖收据与结算结果页后返回大厅；不会点击付费的“直接领香肠”。页面显示今日已领取或非活动时间时直接返回；大厅未找到入口时只提示未找到入口，不推断已领取。";
const SAUSAGE_NOTE: &str = "免费体力：默认点击“掷骰拼一波”（免费，+20~180 体力），每日一次；不会点击付费的“直接领香肠”。\r\n领奖核对：点击后先等领奖收据，出现时点击空白处关闭；再核对结算结果页（含“获得体力”紫色条），核对后点击左下角返回并确认关闭页。\r\n已领取或非活动时间：页面出现“目前非活动时间或已完成香肠领取”横幅时直接返回大厅，不重复点击。\r\n返回大厅：结算页返回后若停在中间页，会先点主页按钮，再在主界面页按一次返回键；无法确认大厅时停止并提示人工核对。";
const GUILD_DESC: &str = "进入公会，确认进入时自动弹出的每日签到收据；再到公会任务页核对并点击一次“一键领取”领取达标档位奖励，最后返回游戏大厅。未加入公会或大厅公会入口无响应时跳过公会任务并继续后续任务，不自动加入、申请或创建公会；不许愿、不捐献、不聊天、不参与公会战。";
const GUILD_NOTE: &str = "执行方式：从大厅点击公会入口；若自动弹出每日签到收据（暗底靶心、人数、币种与确认键齐全），只点击一次确认键关闭收据（进入公会时自动签到，不消耗资源）；再进入公会任务页核对“一键领取”状态并领取一次。\r\n未加入与离线版：点击大厅公会入口后若仍停留在游戏大厅（未加入公会或离线版公会入口不可用/无响应），或停在公会推荐、搜索、申请页面，不点击加入、申请或创建，记录跳过原因并继续后续任务；请先在游戏中手动加入公会或确认公会页面可正常打开。\r\n免费边界：只做免费签到与达标档位领取；不许愿、不捐献、不聊天、不参与公会战，不点击任何消耗货币/钻石/物品的入口。\r\n状态判定：公会任务页“一键领取”两端为金色角标且按钮为亮色时才点击一次；两端灰色且无亮色填色视为暂无达标档位或今日已领取并跳过；其余状态立即报错且不点击。\r\n结果复核：点击后等待奖励弹窗并关闭，复核按钮转为灰色不可用；点击后未出现预期弹窗或画面不符会立即停止并报错，不会重复点击；完成后返回并停在游戏大厅。";

fn market_option_label(id: usize) -> &'static str {
    match id {
        OPT_SILVER_20 => "20%OFF 银酒铃",
        OPT_SILVER_50 => "50%OFF 银酒铃",
        OPT_GOLD_20 => "20%OFF 金酒铃",
        OPT_GOLD_50 => "50%OFF 金酒铃",
        OPT_COIN_SILVER => "金币 银酒铃",
        OPT_COIN_GOLD => "金币 金酒铃",
        _ => "",
    }
}

fn market_options_from_state() -> MarketOptions {
    MarketOptions {
        discount_silver_20: check_state(OPT_SILVER_20),
        discount_silver_50: check_state(OPT_SILVER_50),
        discount_gold_20: check_state(OPT_GOLD_20),
        discount_gold_50: check_state(OPT_GOLD_50),
        coin_silver: check_state(OPT_COIN_SILVER),
        coin_gold: check_state(OPT_COIN_GOLD),
    }
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

/// Linear blend between two BGR-packed colour tokens.
fn lerp_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |shift: u32| -> u32 {
        (((a >> shift) & 0xFF) as f32 * (1.0 - t) + ((b >> shift) & 0xFF) as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    mix(0) | (mix(8) << 8) | (mix(16) << 16)
}

/// Darken faint labels as the glass gets more transparent so text stays readable over wallpapers.
fn readable(color: u32, transparency: u8) -> u32 {
    if transparency == 0 {
        return color;
    }
    let color = if color == MUTED { INK_2 } else { color };
    if transparency >= 75 && color == INK_2 {
        INK
    } else {
        color
    }
}

struct Task {
    name: &'static str,
    desc: &'static str,
    plan: &'static [&'static str],
}

const TASKS: [Task; 10] = [
    Task {
        name: "登录",
        desc: STARTUP_DESC,
        plan: &[],
    },
    Task {
        name: "公会",
        desc: GUILD_DESC,
        plan: &[
            "从大厅进入公会，确认每日签到收据",
            "核对公会任务页并领取一次达标档位奖励",
            "返回游戏大厅并记录结果",
        ],
    },
    Task {
        name: "培欲",
        desc: "一键结算所有已配置房间的契合度，确认回到大厅后继续下一项任务。",
        plan: &[
            "确认大厅或培欲列表，只领取一次契合度",
            "按钮置灰时跳过，结果不明时停止",
            "确认返回大厅，不进房、不消耗 PLAY",
        ],
    },
    Task {
        name: "出击",
        desc: "选择主线、支线、活动或挑战；主线普通刷升级材料、困难刷碎片与突破材料等，可指定章节关卡；支线刷升级材料，活动速通「出包-4」。",
        plan: &[
            "在任务设置中选择出击模式（主线 / 支线 / 活动 / 挑战）",
            "主线：出击 → STORY → 困难难度 → 已解锁三星关卡 → 速通",
            "支线：出击 → 挑战 → 观光工坊 → 果冻工坊 LV1 → 速通或自动战斗",
            "活动：出击 → 活动 → 出发 → 出包-4 → 速通",
            "返回大厅后使用道具或钻石补充能量至满",
        ],
    },
    Task {
        name: "打工",
        desc: "进入打工界面，先识别并点击「一键领取」领取已完成打工的奖励，再识别并点击「一键打工」并在确认面板中提交。",
        plan: &[
            "进入打工界面",
            "识别并点击「一键领取」，关闭奖励弹窗",
            "识别并点击「一键打工」，在确认面板提交",
            "返回游戏大厅并记录结果",
        ],
    },
    Task {
        name: "召唤",
        desc: "进入召唤界面，在常驻召唤卡池执行每日 1 次免费单抽，免费次数用尽即停。",
        plan: &[
            "从游戏大厅进入召唤界面并确认已选中常驻召唤卡池",
            "确认单抽按钮显示 Free（免费）后点击 1 次",
            "关闭揭示与结果画面，确认单抽恢复铃铛价格后返回游戏大厅",
        ],
    },
    Task {
        name: "任务",
        desc: QUEST_DESC,
        plan: &[
            "从大厅进入每日任务页面",
            "领取进度 20 体力宝箱（20 体力）",
            "点击一次“一键领取”并关闭奖励弹层",
            "返回游戏大厅并记录结果",
        ],
    },
    Task {
        name: "市集",
        desc: MARKET_DESC,
        plan: &[
            "从游戏大厅进入每日市集",
            "领取免费商品并按勾选购买付费铃铛",
            "返回游戏大厅并记录结果",
        ],
    },
    Task {
        name: "香肠伯",
        desc: SAUSAGE_DESC,
        plan: &[
            "从游戏大厅右侧进入香肠伯页面",
            "点击“掷骰拼一波”一次并核对领奖收据与结算结果",
            "返回游戏大厅并记录结果",
        ],
    },
    Task {
        name: "更新数据",
        desc: "选择要更新的数据。运行时从游戏大厅开始，结果按类别显示在工具页。",
        plan: &[
            "伙伴识别逐张打开伙伴卡，进入衣架查看造型和解锁状态",
            "背包识别逐个核对道具名称与持有数量",
            "只读本屏完整条目，完成后返回大厅。不会解锁、换装或使用道具",
        ],
    },
];

fn task_index(id: usize) -> Option<usize> {
    TASK_CONTROLS.iter().position(|&v| v == id)
}
fn detail_text(task: &Task) -> String {
    let mut text = format!(
        "【待开发】“{}”尚未接入真实流程。\r\n\r\n计划步骤\r\n",
        task.name
    );
    for (index, step) in task.plan.iter().enumerate() {
        text.push_str(&format!("  {}. {step}\r\n", index + 1));
    }
    text.push_str("\r\n当前状态\r\n  此页仅为任务规划预览，不会向模拟器发送任何操作。\r\n  接入真实流程后，这里会显示可调整的选项。");
    text
}

fn mode_from_control(id: usize) -> Option<SortieMode> {
    match id {
        SORTIE_MODE_STORY => Some(SortieMode::Story),
        SORTIE_MODE_SIDE => Some(SortieMode::Side),
        SORTIE_MODE_ACTIVITY => Some(SortieMode::Activity),
        SORTIE_MODE_CHALLENGE => Some(SortieMode::Challenge),
        _ => None,
    }
}

fn diff_from_control(id: usize) -> Option<StoryDifficulty> {
    match id {
        SORTIE_DIFF_NORMAL => Some(StoryDifficulty::Normal),
        SORTIE_DIFF_HARD => Some(StoryDifficulty::Hard),
        _ => None,
    }
}

fn parse_story_target(chapter_text: &str, stage_text: &str) -> Result<Option<StoryTarget>, String> {
    let chapter = chapter_text.trim();
    let stage = stage_text.trim();
    if chapter.is_empty() && stage.is_empty() {
        return Ok(None);
    }
    if chapter.is_empty() || stage.is_empty() {
        return Err(
            "指定关卡需要同时填写章节和关卡编号（例如章节 2、关卡 4）；两者都留空则自动选择已解锁关卡。"
                .into(),
        );
    }
    let chapter: u16 = chapter
        .parse()
        .map_err(|_| "章节编号无效：请输入 1-99 的数字。".to_string())?;
    let stage: u16 = stage
        .parse()
        .map_err(|_| "关卡编号无效：请输入 1-999 的数字。".to_string())?;
    let target = StoryTarget { chapter, stage };
    target.validate()?;
    Ok(Some(target))
}

fn sortie_detail(mode: SortieMode, difficulty: StoryDifficulty, target_desc: &str) -> String {
    let mut text = format!("当前模式：{}", mode.label());
    if mode == SortieMode::Story {
        text.push_str(&format!(
            "（{}难度 · 刷取{}）\r\n目标关卡：{}\r\n",
            difficulty.label(),
            difficulty.reward_label(),
            target_desc
        ));
    } else {
        text.push_str("\r\n");
    }
    if mode.available() {
        let path = match mode {
            SortieMode::Story => {
                if difficulty == StoryDifficulty::Hard {
                    "执行路径\r\n  出击 → STORY 主线 → 困难难度 → 指定关卡（留空则自动选择最上方已解锁的困难三星关卡）→ 核对 20 体力与 1 次本关次数 → 速通（1 次）→ 完成 → 返回大厅 → 补充能量至满\r\n  困难关卡可刷取角色碎片与突破材料等；可指定章节与关卡，速通缺票、关卡未解锁或费用校验失败时会停止并报错。"
                } else {
                    "执行路径\r\n  出击 → STORY 主线 → 普通难度 → 指定关卡（留空则自动选择最上方已解锁的普通三星关卡）→ 核对 10 体力 → 速通（1 次）→ 完成 → 返回大厅 → 补充能量至满\r\n  普通关卡可刷取升级材料；可指定章节与关卡，速通缺票、关卡未解锁或费用校验失败时会停止并报错。"
                }
            }
            SortieMode::Side => "执行路径\r\n  出击 → 挑战 → 观光工坊 → 果冻工坊 → LV1 → 准备页（速通可用则速通 1 次，否则出击并自动战斗直到结算）→ 返回大厅 → 补充能量至满\r\n  准备页校验费用与次数；战斗失败会提示并返回大厅，不再补充能量。",
            SortieMode::Activity => "执行路径\r\n  出击 → 活动 → 最下方活动票根 → 出发 → 出包-4 → 速通（1 次）→ 完成 → 返回大厅 → 补充能量至满\r\n  优先消耗能量道具；没有可用道具时使用钻石。",
            SortieMode::Challenge => "",
        };
        text.push_str("状态：已接入\r\n\r\n");
        text.push_str(path);
        text.push_str("\r\n\r\n操作\r\n  点击“仅运行出击”只执行当前出击设置。要与其他任务一起运行，请勾选“出击”后点击底部“运行所选任务”。");
    } else {
        text.push_str(&format!(
            "状态：尚未接入\r\n\r\n{}\r\n\r\n请改选“主线”“支线”或“活动”后执行。",
            sortie::unsupported_reason(mode)
        ));
    }
    text
}

fn sortie_summary(outcome: &SortieOutcome) -> String {
    match (outcome.mode, outcome.method) {
        (SortieMode::Story, _) => {
            let difficulty = outcome.story_difficulty.unwrap_or(StoryDifficulty::Hard);
            let target = match outcome.story_target {
                Some(target) => format!("关卡 {}", target.label()),
                None => "自动选择".to_string(),
            };
            format!(
                "主线{}难度（刷取{}）已速通 {} 1 次并返回大厅",
                difficulty.label(),
                difficulty.reward_label(),
                target
            )
        }
        (SortieMode::Side, sortie::SortieMethod::Sweep) => {
            "支线素材关「果冻工坊 LV1」已速通 1 次并返回大厅".to_string()
        }
        (SortieMode::Side, sortie::SortieMethod::Battle) => {
            "支线素材关「果冻工坊 LV1」已自动战斗通关并返回大厅".to_string()
        }
        (SortieMode::Activity, _) => "活动关卡「出包-4」已速通 1 次并返回大厅".to_string(),
        _ => "出击流程完成并返回大厅".to_string(),
    }
}

std::thread_local! {
    static CHECK_STATE: RefCell<HashMap<usize, bool>> = RefCell::new(HashMap::new());
    static OLD_PROCS: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
    static BRUSH_CACHE: RefCell<HashMap<u32, isize>> = RefCell::new(HashMap::new());
    static UI_SCALE: Cell<f32> = const { Cell::new(1.0) };
    static HOVER: Cell<usize> = const { Cell::new(0) };
}

fn hover_id() -> usize {
    HOVER.with(|h| h.get())
}

/// Track the control under the cursor so owner-drawn widgets can render a
/// hover state. Returns true when the hovered control changed.
unsafe fn track_hover(hwnd: HWND, msg: u32) -> bool {
    let id = GetDlgCtrlID(hwnd) as usize;
    if msg == WM_MOUSEMOVE {
        if hover_id() != id {
            HOVER.with(|h| h.set(id));
            let mut tme = TRACKMOUSEEVENT {
                cbSize: mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            return true;
        }
    } else if msg == WM_MOUSELEAVE && hover_id() == id {
        HOVER.with(|h| h.set(0));
        return true;
    }
    false
}

fn ui_scale() -> f32 {
    UI_SCALE.with(|s| s.get())
}

fn set_ui_scale(scale: f32) {
    UI_SCALE.with(|s| s.set(scale.max(0.5)));
}

fn sp(v: i32) -> i32 {
    (v as f32 * ui_scale()).round() as i32
}

fn rect_scaled(rect: RECT) -> RECT {
    let s = ui_scale();
    if (s - 1.0).abs() < 0.001 {
        return rect;
    }
    RECT {
        left: (rect.left as f32 * s).round() as i32,
        top: (rect.top as f32 * s).round() as i32,
        right: (rect.right as f32 * s).round() as i32,
        bottom: (rect.bottom as f32 * s).round() as i32,
    }
}

fn rect_logical(rect: RECT) -> RECT {
    let s = ui_scale();
    if (s - 1.0).abs() < 0.001 {
        return rect;
    }
    RECT {
        left: (rect.left as f32 / s).round() as i32,
        top: (rect.top as f32 / s).round() as i32,
        right: (rect.right as f32 / s).round() as i32,
        bottom: (rect.bottom as f32 / s).round() as i32,
    }
}

fn check_state(id: usize) -> bool {
    CHECK_STATE.with(|m| *m.borrow().get(&id).unwrap_or(&false))
}

fn set_check_state(id: usize, on: bool) {
    CHECK_STATE.with(|m| {
        m.borrow_mut().insert(id, on);
    });
}

unsafe fn cached_brush(color: u32) -> isize {
    BRUSH_CACHE.with(|cache| {
        if let Some(brush) = cache.borrow().get(&color) {
            return *brush;
        }
        let brush = CreateSolidBrush(color);
        cache.borrow_mut().insert(color, brush as isize);
        brush as isize
    })
}

#[derive(Clone, Copy)]
struct B4 {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl B4 {
    fn inset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - 2 * dx).max(1),
            h: (self.h - 2 * dy).max(1),
        }
    }
    fn right(self) -> i32 {
        self.x + self.w
    }
    fn bottom(self) -> i32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy)]
struct Geometry {
    left: B4,
    middle: B4,
    right: B4,
    tasks_title_y: i32,
    rows_y: i32,
    row_step: i32,
    row_h: i32,
    add_task: B4,
    all: B4,
    none: B4,
    panel_title_y: i32,
    path_box: B4,
    browse: B4,
    port_box: B4,
    connect: B4,
    refresh: B4,
    diagnose: B4,
    done_box: B4,
    report_title_y: i32,
    log_box: B4,
    clear: B4,
    set_card: B4,
    set_path_box: B4,
    set_browse: B4,
    set_port_box: B4,
    set_connect: B4,
    set_refresh: B4,
    set_diagnose: B4,
    set_wall_box: B4,
    set_wall_browse: B4,
    set_wall_clear: B4,
    set_devices: B4,
    help_body: B4,
    footer_y: i32,
    login: B4,
}

impl Geometry {
    fn new(w: i32, h: i32) -> Self {
        let top = 60;
        let footer_y = h - 58;
        let bottom = footer_y - 12;
        let left_w = (((w as f32) * 0.225) as i32).clamp(244, 288);
        let login = B4 {
            x: 36,
            y: footer_y + 8,
            w: left_w - 24,
            h: 42,
        };
        let right_w = (((w as f32) * 0.30) as i32).clamp(320, 404);
        let left = B4 {
            x: 24,
            y: top,
            w: left_w,
            h: bottom - top,
        };
        let right = B4 {
            x: w - 24 - right_w,
            y: top,
            w: right_w,
            h: bottom - top,
        };
        let middle = B4 {
            x: left.right() + 16,
            y: top,
            w: (right.x - 16 - left.right()).max(360),
            h: bottom - top,
        };
        let tasks_title_y = top + 14;
        let rows_y = top + 54;
        let all_y = bottom - 56 - 34;
        let rows = UPDATE_INDEX as i32; // The optional update task starts outside the list.
        let avail = all_y - 10 - rows_y;
        let row_step = (avail / rows).clamp(44, 50);
        let row_h = (row_step - 6).max(34);
        let add_task = B4 {
            x: left.x + 12,
            y: all_y,
            w: 38,
            h: 34,
        };
        let bw = (left.w - 24 - add_task.w - 2 * 6) / 2;
        let all = B4 {
            x: add_task.right() + 6,
            w: bw,
            ..add_task
        };
        let none = B4 {
            x: all.right() + 6,
            ..all
        };
        let panel_title_y = top + 14;
        let done_box = B4 {
            x: login.x,
            y: bottom - 42,
            w: login.w,
            h: 36,
        };
        let content_bottom = bottom - 12;
        let buttons_y = content_bottom - 36;
        let connect = B4 {
            x: middle.x + 22,
            y: buttons_y,
            w: 112,
            h: 36,
        };
        let refresh = B4 {
            x: connect.right() + 8,
            y: buttons_y,
            w: 76,
            h: 36,
        };
        let diagnose = B4 {
            x: refresh.right() + 8,
            y: buttons_y,
            w: 76,
            h: 36,
        };
        let port_row_y = buttons_y - 8 - 36;
        // Align both field labels with the instance and app selectors above.
        let field_x = middle.x + 22 + 70;
        let field_width = middle.right() - 22 - field_x;
        let port_box = B4 {
            x: field_x,
            y: port_row_y,
            w: field_width,
            h: 36,
        };
        let path_box = B4 {
            x: field_x,
            y: port_row_y - 8 - 36,
            w: field_width - 8 - 84,
            h: 36,
        };
        let browse = B4 {
            x: path_box.right() + 8,
            y: path_box.y,
            w: 84,
            h: 36,
        };
        let report_title_y = top + 14;
        let log_box = B4 {
            x: right.x + 12,
            y: top + 50,
            w: right.w - 24,
            h: (right.bottom() - 12 - (top + 50)).max(120),
        };
        let clear = B4 {
            x: right.right() - 18 - 84,
            y: top + 11,
            w: 84,
            h: 30,
        };
        // Settings keeps the daily rail alignment and uses the full remaining width.
        let set_card = B4 {
            x: middle.x,
            y: top,
            w: right.right() - middle.x,
            h: bottom - top,
        };
        let set_devices = B4 {
            x: set_card.x + 24,
            y: top + 304,
            w: set_card.w - 48,
            h: (set_card.h - 328).clamp(88, 3 * DEVICE_ROW + 2 * DEVICE_PAD),
        };
        let set_path_box = B4 {
            x: set_card.x + 24,
            y: set_card.y + 100,
            w: set_card.w - 48 - 8 - 84,
            h: 36,
        };
        let set_browse = B4 {
            x: set_path_box.right() + 8,
            y: set_path_box.y,
            w: 84,
            h: 36,
        };
        let set_port_box = B4 {
            x: set_card.x + 24,
            y: set_card.y + 174,
            w: 200,
            h: 36,
        };
        let set_connect = B4 {
            x: set_port_box.right() + 8,
            y: set_port_box.y,
            w: 96,
            h: 36,
        };
        let set_refresh = B4 {
            x: set_connect.right() + 8,
            y: set_port_box.y,
            w: 68,
            h: 36,
        };
        let set_diagnose = B4 {
            x: set_refresh.right() + 8,
            y: set_port_box.y,
            w: 68,
            h: 36,
        };
        let set_wall_box = B4 {
            x: set_card.x + 24,
            y: set_card.y + 110,
            w: set_card.w - 48 - 8 - 84 - 8 - 84,
            h: 36,
        };
        let set_wall_browse = B4 {
            x: set_wall_box.right() + 8,
            y: set_wall_box.y,
            w: 84,
            h: 36,
        };
        let set_wall_clear = B4 {
            x: set_wall_browse.right() + 8,
            y: set_wall_box.y,
            w: 84,
            h: 36,
        };
        let help_body = set_card.inset(24, 0);
        let help_body = B4 {
            y: top + 88,
            h: set_card.h - 110,
            ..help_body
        };
        Self {
            left,
            middle,
            right,
            tasks_title_y,
            rows_y,
            row_step,
            row_h,
            add_task,
            all,
            none,
            panel_title_y,
            path_box,
            browse,
            port_box,
            connect,
            refresh,
            diagnose,
            done_box,
            report_title_y,
            log_box,
            clear,
            set_card,
            set_path_box,
            set_browse,
            set_port_box,
            set_connect,
            set_refresh,
            set_diagnose,
            set_wall_box,
            set_wall_browse,
            set_wall_clear,
            set_devices,
            help_body,
            footer_y,
            login,
        }
    }
}

#[derive(Clone, Copy)]
struct Fonts {
    regular: HFONT,
    medium: HFONT,
    semibold: HFONT,
    small: HFONT,
    small_bold: HFONT,
    label_bold: HFONT,
    section: HFONT,
    title: HFONT,
    log: HFONT,
}

impl Fonts {
    unsafe fn new(scale: f32) -> Self {
        Self {
            regular: font(13, FW_NORMAL, scale),
            medium: font(13, FW_MEDIUM, scale),
            semibold: font(13, FW_SEMIBOLD, scale),
            small: font(12, FW_NORMAL, scale),
            small_bold: font(12, FW_SEMIBOLD, scale),
            label_bold: font(12, FW_SEMIBOLD, scale),
            section: font(16, FW_SEMIBOLD, scale),
            title: font(20, FW_SEMIBOLD, scale),
            log: font(12, FW_NORMAL, scale),
        }
    }

    unsafe fn delete(self) {
        for face in [
            self.regular,
            self.medium,
            self.semibold,
            self.small,
            self.small_bold,
            self.label_bold,
            self.section,
            self.title,
            self.log,
        ] {
            DeleteObject(face);
        }
    }
}

enum Request {
    Info(Device, ScanOptions, Option<InfoChannel>),
    Refresh,
    Connect(String),
    Diagnose(Device),
    Apps(Device),
    Login(Device),
    Market(Device, MarketOptions),
    Sortie(Device, SortieSettings),
    Summon(Device),
    Quest(Device),
    Guild(Device),
    Pet(Device),
    Push(
        Device,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        mpsc::Sender<String>,
    ),
    Work(Device),
    Sausage(Device),
    CloseGame(Device),
    Screenshot(Device, Option<Result<CaptureConfig, String>>),
}

/// 启动选项在任务线程中的运行时快照。
#[derive(Clone, Debug)]
struct RunOptions {
    launch_client: bool,
    capture: Option<Result<CaptureConfig, String>>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            launch_client: true,
            capture: None,
        }
    }
}

struct ScreenshotOutcome {
    path: PathBuf,
    width: u32,
    height: u32,
    enhanced: bool,
}

/// 任务截图拦截：开启 MuMu 截屏增强时，把 `exec-out screencap -p` 改走 MuMu IPC。
struct CaptureTransport<'a, T: Transport> {
    inner: AppTransport<'a, T>,
    capture: Option<CaptureConfig>,
}

impl<T: Transport> Transport for CaptureTransport<'_, T> {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        if let Some(config) = &self.capture {
            if matches!(args, ["-s", _, "exec-out", "screencap", "-p"]) {
                return mumu_capture::capture_png(config).map(|frame| frame.png);
            }
        }
        self.inner.run(args)
    }
}

struct ActiveRun {
    completion: Option<Completion>,
    app: GameApp,
    device: Device,
    path: String,
    tasks: Vec<String>,
    purchases: usize,
}

fn device_label(device: &Device) -> String {
    match ports::local_port(&device.serial) {
        Some(port) => format!("本机 · {port}"),
        None => device.serial.clone(),
    }
}

fn purchase_labels(options: &MarketOptions) -> Vec<&'static str> {
    [
        (options.discount_silver_20, OPT_SILVER_20),
        (options.discount_silver_50, OPT_SILVER_50),
        (options.discount_gold_20, OPT_GOLD_20),
        (options.discount_gold_50, OPT_GOLD_50),
        (options.coin_silver, OPT_COIN_SILVER),
        (options.coin_gold, OPT_COIN_GOLD),
    ]
    .into_iter()
    .filter(|(enabled, _)| *enabled)
    .map(|(_, id)| market_option_label(id))
    .collect()
}

enum Response {
    Info(Result<String, String>),
    TargetLost(String),
    CloseGame(Device),
    Devices(Discovery, bool),
    Version(Device, Version),
    Apps(Device, Result<Vec<GameApp>, String>),
    Login(Device, LoginOutcome),
    Market(Device, MarketOutcome),
    Sortie(Device, Result<SortieOutcome, String>),
    Summon(Device, Result<SummonOutcome, String>),
    Quest(Device, Result<QuestOutcome, String>),
    Guild(Device, Result<GuildOutcome, String>),
    Pet(Device, Result<Settlement, String>),
    Push(Device, Result<String, String>),
    Work(Device, WorkOutcome),
    Sausage(Device, Result<SausageOutcome, String>),
    Screenshot(Device, Result<ScreenshotOutcome, String>),
}
type Outcome = Result<Response, String>;

impl Request {
    fn task_name(&self) -> Option<&str> {
        match self {
            Self::Info(_, opts, _) => Some(&opts.name),
            Self::Login(..) => Some("登录"),
            Self::Market(..) => Some("市集"),
            Self::Sortie(..) => Some("出击"),
            Self::Summon(..) => Some("召唤"),
            Self::Quest(..) => Some("任务"),
            Self::Guild(..) => Some("公会"),
            Self::Pet(..) => Some("培欲"),
            Self::Push(..) => Some("一键过主线"),
            Self::Work(..) => Some("打工"),
            Self::Sausage(..) => Some("香肠伯"),
            _ => None,
        }
    }

    fn task_device(&self) -> Option<&Device> {
        match self {
            Self::Info(d, ..)
            | Self::Login(d)
            | Self::Market(d, _)
            | Self::Sortie(d, _)
            | Self::Summon(d)
            | Self::Quest(d)
            | Self::Guild(d)
            | Self::Pet(d)
            | Self::Push(d, ..)
            | Self::Work(d)
            | Self::Sausage(d)
            | Self::CloseGame(d) => Some(d),
            _ => None,
        }
    }

    fn run(
        self,
        adb: Adb<Program>,
        auto_detect: bool,
        selected: Option<GameApp>,
        options: RunOptions,
    ) -> Outcome {
        let Some(device) = self.task_device().cloned() else {
            return self.connection(&adb, auto_detect);
        };
        // Check both boundaries on the worker. A stale success must never advance the queue.
        let verify = || -> Result<(), String> {
            let list = adb.devices()?;
            let mut matching = list.iter().filter(|item| item.serial == device.serial);
            if matching.next() != Some(&device) || matching.next().is_some() {
                return Err("设备已断开或连接身份已变化。".into());
            }
            Ok(())
        };
        if let Err(reason) = verify() {
            return Ok(Response::TargetLost(reason));
        }
        let app = selected.ok_or("请先选择目标应用。")?;
        if !profiles::apps(&adb, &device)?.contains(&app) {
            return Ok(Response::TargetLost(
                "所选应用或 Android 用户已变化。".into(),
            ));
        }
        let base = AppTransport { adb: &adb, app };
        if !matches!(self, Self::Login(_)) {
            if let Err(reason) = base.check_foreground(&device.serial) {
                if !options.launch_client {
                    return Err(reason);
                }
                adb.launch(&device, app.package)
                    .map_err(|e| format!("自动启动客户端失败：{e}"))?;
                let mut foreground = false;
                for _ in 0..20 {
                    if base.check_foreground(&device.serial).is_ok() {
                        foreground = true;
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(300));
                }
                if !foreground {
                    return Err(format!(
                        "已请求启动 XXL {}，但未能确认应用进入前台，请检查模拟器画面后重试。",
                        app.label()
                    ));
                }
            }
        }
        let capture = match options.capture {
            Some(Ok(config)) => Some(config),
            Some(Err(reason)) => return Err(reason),
            None => None,
        };
        let guarded = Adb(CaptureTransport {
            inner: base,
            capture,
        });
        let result = self.execute(&guarded, app);
        match verify() {
            Ok(()) => result,
            Err(reason) => Ok(Response::TargetLost(reason)),
        }
    }

    fn connection(self, adb: &Adb<Program>, auto_detect: bool) -> Outcome {
        match self {
            Self::Refresh => {
                let result = if auto_detect {
                    ports::refresh(adb)?
                } else {
                    Discovery::manual(adb.devices()?)
                };
                Ok(Response::Devices(result, false))
            }
            Self::Connect(port) => {
                let result = if auto_detect {
                    ports::connect(adb, &port)?
                } else {
                    Discovery::manual(adb.connect(&port)?)
                };
                Ok(Response::Devices(result, true))
            }
            Self::Diagnose(device) => {
                let version = adb.diagnose(&device)?;
                Ok(Response::Version(device, version))
            }
            Self::Apps(device) => {
                let apps = profiles::apps(adb, &device);
                Ok(Response::Apps(device, apps))
            }
            Self::Screenshot(device, capture) => {
                if !adb.devices()?.iter().any(|item| item == &device) {
                    return Ok(Response::TargetLost("设备已断开或连接身份已变化。".into()));
                }
                let outcome = (|| -> Result<ScreenshotOutcome, String> {
                    let (width, height, png, enhanced) = match capture {
                        Some(Ok(config)) => {
                            let frame = mumu_capture::capture_png(&config)?;
                            (frame.width, frame.height, frame.png, true)
                        }
                        Some(Err(reason)) => return Err(reason),
                        None => {
                            let frame = adb.quick_screenshot(&device)?;
                            let png = mumu_capture::encode_bgra_png(
                                frame.width,
                                frame.height,
                                &frame.bgra,
                            )?;
                            (frame.width, frame.height, png, false)
                        }
                    };
                    let path =
                        config_path("startup-screenshot.png").ok_or("无法定位截图保存目录。")?;
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir)
                            .map_err(|e| format!("无法创建截图目录：{e}"))?;
                    }
                    std::fs::write(&path, png).map_err(|e| format!("无法保存截图：{e}"))?;
                    Ok(ScreenshotOutcome {
                        path,
                        width,
                        height,
                        enhanced,
                    })
                })();
                Ok(Response::Screenshot(device, outcome))
            }
            _ => Err("无效的连接请求。".into()),
        }
    }

    fn execute<T: maa_xxl::adb::Transport>(self, adb: &Adb<T>, app: GameApp) -> Outcome {
        match self {
            Self::Info(d, mode, channel) => {
                let (stop, events) = channel.ok_or("识别未能启动。")?;
                Ok(Response::Info(maa_xxl::user_info::scan(
                    adb,
                    &d,
                    maa_xxl::user_info::Mode::Daily {
                        roles: mode.roles,
                        bag: mode.bag,
                    },
                    stop,
                    events,
                )))
            }
            Self::CloseGame(device) => {
                completion::close_game(adb, &device, app)?;
                Ok(Response::CloseGame(device))
            }
            Self::Login(device) => {
                let outcome = login::login_package(adb, &device, app.package)?;
                Ok(Response::Login(device, outcome))
            }
            Self::Market(device, options) => {
                let outcome = market::run(adb, &device, options)?;
                Ok(Response::Market(device, outcome))
            }
            Self::Sortie(device, settings) => {
                let outcome = if settings.mode.available() {
                    sortie::sortie(adb, &device, settings)
                } else {
                    Err(sortie::unsupported_reason(settings.mode))
                };
                Ok(Response::Sortie(device, outcome))
            }
            Self::Summon(device) => {
                let outcome = summon::run(adb, &device);
                Ok(Response::Summon(device, outcome))
            }
            Self::Quest(device) => {
                let outcome = quest::run(adb, &device);
                Ok(Response::Quest(device, outcome))
            }
            Self::Push(device, stop, events) => {
                let result = maa_xxl::story::push_story(adb, &device, &stop, |line| {
                    let _ = events.send(line.to_string());
                });
                Ok(Response::Push(device, result))
            }
            Self::Pet(device) => {
                let result = pet::run(adb, &device);
                Ok(Response::Pet(device, result))
            }
            Self::Guild(device) => {
                let outcome = guild::run(adb, &device);
                Ok(Response::Guild(device, outcome))
            }
            Self::Work(device) => {
                let outcome = work::run(adb, &device)?;
                Ok(Response::Work(device, outcome))
            }
            Self::Sausage(device) => {
                let outcome = sausage::run(adb, &device);
                Ok(Response::Sausage(device, outcome))
            }
            _ => Err("无效的任务请求。".into()),
        }
    }
}

struct Wallpaper {
    bitmap: *mut windows_sys::Win32::Graphics::GdiPlus::GpImage,
    width: u32,
    height: u32,
}

struct SceneCache {
    dc: HDC,
    bmp: HBITMAP,
    cw: i32,
    ch: i32,
    scale: f32,
    key: (usize, u8, u8, u8, u8, u8, u32, bool, bool, u8),
    base_dc: HDC,
    base_bmp: HBITMAP,
    base_key: (u32, u8),
}

struct App {
    info: InfoPanel,
    push_stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    push_events: RefCell<Option<Receiver<String>>>,
    quick_status: RefCell<String>,
    hwnd: HWND,
    fonts: Cell<Fonts>,
    scale: Cell<f32>,
    tab: Cell<u8>,
    settings_section: Cell<usize>,
    updates: Updates,
    focus_task: Cell<usize>,
    daily: daily_list::DailyList,
    config: Config,
    viewport: Viewport,
    sortie_mode: Cell<SortieMode>,
    sortie_difficulty: Cell<StoryDifficulty>,
    devices: RefCell<Vec<Device>>,
    picker: targets::Picker,
    manual_path: Cell<bool>,
    shutdown: ShutdownCountdown,
    pending: RefCell<Option<Receiver<Outcome>>>,
    queue: RefCell<VecDeque<(Request, PathBuf)>>,
    active: RefCell<Option<ActiveRun>>,
    discard: Cell<bool>,
    login_started: Cell<Option<Instant>>,
    login_shown_secs: Cell<u64>,
    task_kind: Cell<u8>,
    log_lines: RefCell<Vec<String>>,
    wallpaper: RefCell<Option<Wallpaper>>,
    wallpaper_version: Cell<u32>,
    wallpaper_saved: Cell<bool>,
    ui_transparency: Cell<u8>,
    startup: RefCell<startup::StartupState>,
    visible_controls: Cell<[bool; CONTROL_LIMIT]>,
    placed: RefCell<Vec<Option<[i32; 4]>>>,
    pending_moves: RefCell<Vec<(usize, HWND, [i32; 4])>>,
    texts: RefCell<Vec<Option<String>>>,
    scene: RefCell<Option<SceneCache>>,
}

pub fn run() -> Result<(), String> {
    // SAFETY: The class name lives for the process lifetime. The address of app
    // stays valid from GWLP_USERDATA assignment until WM_NCDESTROY clears it.
    unsafe {
        // Opt into Per-Monitor V2 DPI awareness before any window or metric is
        // created, otherwise Windows bitmap-scales the whole UI on 125%/150% displays.
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            let _ = SetProcessDpiAwareness(2);
        }
        let instance = GetModuleHandleW(ptr::null());
        if instance.is_null() {
            return Err("无法获取 Windows 应用实例。".into());
        }
        let mut gdiplus_token: usize = 0;
        let mut gdiplus_input: GdiplusStartupInput = mem::zeroed();
        gdiplus_input.GdiplusVersion = 1;
        if GdiplusStartup(&mut gdiplus_token, &gdiplus_input, ptr::null_mut()) != 0 {
            return Err("无法初始化图形组件。".into());
        }
        let main = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszClassName: w!("MaaXXLMainWindow"),
            ..mem::zeroed()
        };
        if RegisterClassW(&main) == 0 {
            GdiplusShutdown(gdiplus_token);
            return Err("无法注册窗口。".into());
        }
        let system_dpi = GetDpiForSystem().max(96) as f32;
        let system_scale = system_dpi / 96.0;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let win_w = ((1200.0 * system_scale) as i32).min(screen_w - (36.0 * system_scale) as i32);
        let win_h = ((800.0 * system_scale) as i32).min(screen_h - (90.0 * system_scale) as i32);
        let hwnd = CreateWindowExW(
            0,
            main.lpszClassName,
            w!("MaaXXL"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            win_w.max(400),
            win_h.max(300),
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            GdiplusShutdown(gdiplus_token);
            return Err("无法创建 MaaXXL 窗口。".into());
        }
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        set_ui_scale(scale);
        let app = App {
            info: InfoPanel::default(),
            push_stop: Default::default(),
            push_events: Default::default(),
            quick_status: Default::default(),
            hwnd,
            fonts: Cell::new(Fonts::new(scale)),
            scale: Cell::new(scale),
            tab: Cell::new(PAGE_DAILY),
            settings_section: Cell::new(NAV_CONNECTION),
            updates: Updates::default(),
            focus_task: Cell::new(0),
            daily: daily_list::DailyList::default(),
            config: Config::default(),
            viewport: Viewport::default(),
            sortie_mode: Cell::new(SortieMode::Activity),
            sortie_difficulty: Cell::new(StoryDifficulty::Normal),
            devices: RefCell::default(),
            picker: targets::Picker::default(),
            manual_path: Cell::new(false),
            shutdown: ShutdownCountdown::default(),
            pending: RefCell::default(),
            queue: RefCell::default(),
            active: RefCell::default(),
            discard: Cell::new(false),
            login_started: Cell::new(None),
            login_shown_secs: Cell::new(0),
            task_kind: Cell::new(0),
            log_lines: RefCell::default(),
            wallpaper: RefCell::default(),
            wallpaper_version: Cell::new(0),
            wallpaper_saved: Cell::new(false),
            ui_transparency: Cell::new(load_ui_transparency()),
            startup: RefCell::new(startup::load_startup()),
            // Every child is created with WS_VISIBLE, so the cache must start true
            // or the first layout would never hide inactive pages.
            visible_controls: Cell::new([true; CONTROL_LIMIT]),
            placed: RefCell::new(vec![None; CONTROL_LIMIT]),
            pending_moves: RefCell::default(),
            texts: RefCell::new(vec![None; CONTROL_LIMIT]),
            scene: RefCell::default(),
        };
        if let Err(e) = app.create_controls() {
            DestroyWindow(hwnd);
            app.fonts.get().delete();
            GdiplusShutdown(gdiplus_token);
            return Err(e);
        }
        app.restore_daily();
        app.init_wallpaper();
        app.init_transparency();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr::addr_of!(app) as isize);
        app.layout();
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        app.append_log("MaaXXL 已启动。");
        app.start_resource_auto_update();
        let path = app.text(PATH);
        if !path.trim().is_empty() {
            app.append_log(&format!("已载入 ADB：{}", path.trim()));
        }
        if !check_state(AUTO_DETECT) {
            app.connection_feedback("自动检测已关闭。请确认 ADB 路径后刷新，或手动连接端口。");
        } else if ports::is_mumu(std::path::Path::new(path.trim())) {
            app.start(Request::Refresh);
        } else {
            app.connection_feedback("未检测到已注册的 MuMu，请确认本机 adb.exe 路径后刷新。");
        }
        let mut msg = mem::zeroed::<MSG>();
        let result = loop {
            match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                -1 => {
                    DestroyWindow(hwnd);
                    break Err("读取窗口消息失败。".into());
                }
                0 => break Ok(()),
                _ => {}
            }
            // A focused edit may handle the wheel itself even when the pointer is over the list.
            if msg.message == WM_MOUSEWHEEL && app.daily_wheel(msg.wParam, msg.lParam) {
                continue;
            }
            if msg.message == WM_KEYDOWN {
                if msg.wParam == VK_ESCAPE as usize && app.daily.dragging() {
                    app.cancel_task_drag();
                    ReleaseCapture();
                    continue;
                }
                if msg.wParam == VK_TAB as usize {
                    // Multiline EDIT controls claim Tab even when read-only.
                    if [LOG, DETAIL_BODY, BATTLE_DETAIL, SETTINGS_HELP, INFO_RESULTS]
                        .iter()
                        .any(|&id| msg.hwnd == app.control(id))
                    {
                        let backward = GetKeyState(VK_SHIFT as i32) < 0;
                        let next = GetNextDlgTabItem(hwnd, msg.hwnd, backward.into());
                        if !next.is_null() {
                            SetFocus(next);
                            continue;
                        }
                    }
                    if IsDialogMessageW(hwnd, &msg) != 0 {
                        continue;
                    }
                }
                if msg.wParam == 0x74 || (msg.wParam == 0x52 && GetKeyState(0x11) < 0) {
                    app.start(Request::Refresh);
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        };
        app.dispose_graphics();
        app.fonts.get().delete();
        GdiplusShutdown(gdiplus_token);
        result
    }
}

unsafe fn font(size: i32, weight: u32, scale: f32) -> HFONT {
    CreateFontW(
        -((size as f32 * scale).round() as i32),
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        w!("Microsoft YaHei UI"),
    )
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        let min = &mut (*(lp as *mut MINMAXINFO)).ptMinTrackSize;
        let dpi = if hwnd.is_null() {
            GetDpiForSystem()
        } else {
            GetDpiForWindow(hwnd)
        }
        .max(96) as f32;
        let scale = dpi / 96.0;
        min.x = (1080.0 * scale).round() as i32;
        min.y = (700.0 * scale).round() as i32;
        return 0;
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    if msg == WM_DESTROY {
        if let Some(app) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref() {
            app.push_stop.store(true, Ordering::Release);
        }
        PostQuitMessage(0);
        return 0;
    }
    if let Some(app) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref() {
        match msg {
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                app.control_color(msg, wp as HDC, lp as HWND)
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut paint = mem::zeroed::<PAINTSTRUCT>();
                let hdc = BeginPaint(hwnd, &mut paint);
                app.paint_surface(hdc);
                EndPaint(hwnd, &paint);
                0
            }
            WM_DRAWITEM => {
                app.draw_own_item(lp as *const DRAWITEMSTRUCT);
                1
            }
            WM_MEASUREITEM => {
                app.measure_own_item(lp as *mut MEASUREITEMSTRUCT);
                1
            }
            WM_SIZE => {
                app.layout();
                0
            }
            WM_MOUSEWHEEL if app.daily_wheel(wp, lp) => 0,
            WM_VSCROLL if lp as HWND == app.control(PANEL_SCROLL) => {
                app.panel_scroll(wp);
                0
            }
            WM_VSCROLL if lp as HWND == app.control(TASK_SCROLL) => {
                app.scroll_tasks(wp);
                0
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if app.daily.dragging() => {
                app.move_task_pointer((lp >> 16) as i16 as i32, msg == WM_LBUTTONUP);
                0
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if app.daily.dragging() {
                    app.cancel_task_drag();
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_VIEW_TASK if app.tab.get() == PAGE_DAILY => {
                if let Some(index) = task_index(wp) {
                    app.press_task_name(index, lp as i32);
                }
                0
            }
            // A disabled button sends pointer input to its parent. Keep browsing available
            // during a run without enabling the checkbox or changing the active queue.
            WM_LBUTTONDOWN if app.tab.get() == 0 && app.pending.borrow().is_some() => {
                let mut point = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                // The hidden settings rail occupies the same coordinates as the task names.
                let child = ChildWindowFromPointEx(hwnd, point, CWP_SKIPINVISIBLE);
                if let Some(index) = task_index(GetDlgCtrlID(child) as usize) {
                    let y = point.y;
                    MapWindowPoints(hwnd, child, &mut point, 1);
                    if point.x >= sp(TASK_CHECK_WIDTH) {
                        app.press_task_name(index, y);
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = wp & 0xffff;
                let event = (wp >> 16) as u32;
                app.command(id, event);
                if SETTING_TEXT.with(Cell::get) == 0
                    && (task_index(id).is_some()
                        || removed_index(id).is_some()
                        || matches!(id, ALL | NONE | SORTIE_CHAPTER | SORTIE_STAGE)
                        || mode_from_control(id).is_some()
                        || diff_from_control(id).is_some()
                        || (id == ADD_TASK && event == CBN_SELENDOK))
                {
                    app.daily_changed();
                }
                0
            }
            WM_CLOSE => {
                app.save_daily();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_TIMER if wp == SAVE_TIMER => {
                app.save_daily();
                0
            }
            WM_TIMER if wp == completion::SHUTDOWN_TIMER => {
                app.tick_shutdown();
                0
            }
            WM_TIMER if wp == UPDATE_TIMER => {
                app.poll_update();
                0
            }
            WM_TIMER if wp == AUTO_UPDATE_TIMER => {
                app.poll_auto_update();
                0
            }
            WM_TIMER if wp == daily_list::TASK_DRAG_TIMER => {
                app.task_drag_tick();
                0
            }
            WM_TIMER if wp == TIMER => {
                app.poll();
                0
            }
            WM_DPICHANGED_RAW => {
                app.on_dpi_changed(wp, lp as *const RECT);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

impl App {
    fn fonts(&self) -> Fonts {
        self.fonts.get()
    }

    fn glass(&self) -> Glass {
        glass(self.ui_transparency.get())
    }

    unsafe fn control(&self, id: usize) -> HWND {
        GetDlgItem(self.hwnd, id as i32)
    }

    unsafe fn apply_fonts(&self) {
        let f = self.fonts.get();
        for id in 100usize..CONTROL_LIMIT {
            let child = self.control(id);
            if child.is_null() {
                continue;
            }
            let handle = match id {
                HEADER => f.title,
                TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | SETTINGS_HELP_TITLE | REPORT_TITLE
                | WALLPAPER_TITLE | NAV_TITLE | BATTLE_TITLE | INFO_TITLE | UPDATES_TITLE => {
                    f.section
                }
                PROGRAM_TITLE | RESOURCES_TITLE => f.semibold,
                PANEL_DESC | SETTINGS_HELP | DETAIL_BODY | BATTLE_DETAIL | INFO_RESULTS => {
                    f.regular
                }
                LOG => f.log,
                DEV_EMPTY
                | BATTLE_HINT
                | INFO_HELP
                | startup::ST_HINT
                | startup::ST_MUMU_HINT
                | startup::ST_STATUS => f.small,
                DONE_LABEL => f.label_bold,
                PATH_LABEL
                | PORT_LABEL
                | DEV_LABEL
                | APP_LABEL
                | ROLE_LABEL
                | WALLPAPER_LABEL
                | OPACITY_LABEL
                | startup::ST_CLIENT_LABEL
                | startup::ST_PROFILE_LABEL
                | startup::ST_TOUCH_LABEL
                | startup::ST_MUMU_LABEL
                | startup::ST_BRIDGE_LABEL => f.label_bold,
                _ => f.regular,
            };
            SendMessageW(child, WM_SETFONT, handle as usize, 1);
        }
    }

    unsafe fn apply_metrics(&self) {
        let s = self.scale.get();
        // Owner-drawn rows and the editable selection have independent heights.
        // Reserve the full font height in the edit, including its internal leading.
        let port = self.control(PORT);
        let dc = GetDC(port);
        let old = SelectObject(dc, self.fonts().regular);
        let mut metrics = mem::zeroed::<TEXTMETRICW>();
        if GetTextMetricsW(dc, &mut metrics) != 0 {
            SendMessageW(
                port,
                CB_SETITEMHEIGHT,
                usize::MAX,
                metrics.tmHeight as isize,
            );
        }
        SelectObject(dc, old);
        ReleaseDC(port, dc);
        SendMessageW(port, CB_SETITEMHEIGHT, 0, sp(PORT_ROW) as isize);
        SendMessageW(self.control(INSTANCE), CB_SETITEMHEIGHT, 0, sp(30) as isize);
        SendMessageW(
            self.control(INSTANCE),
            CB_SETITEMHEIGHT,
            usize::MAX,
            sp(20) as isize,
        );
        for id in [INSTANCE, APPLICATION, ROLE, DONE_LABEL] {
            let combo = self.control(id);
            SendMessageW(combo, CB_SETITEMHEIGHT, 0, sp(32) as isize);
            SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, sp(28) as isize);
        }
        for id in startup::STARTUP_COMBOS {
            let combo = self.control(id);
            SendMessageW(combo, CB_SETITEMHEIGHT, 0, sp(32) as isize);
            SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, sp(28) as isize);
        }
        let list = self.control(DEVICES);
        if !list.is_null() {
            SendMessageW(list, LB_SETITEMHEIGHT, 0, sp(DEVICE_ROW) as isize);
        }
        for id in [
            PATH,
            LOG,
            DETAIL_BODY,
            BATTLE_DETAIL,
            INFO_RESULTS,
            SORTIE_CHAPTER,
            SORTIE_STAGE,
            WALLPAPER_PATH,
            startup::ST_MUMU_PATH,
            startup::ST_BRIDGE_INDEX,
        ] {
            let hwnd = self.control(id);
            if hwnd.is_null() {
                continue;
            }
            let margin = if id == PATH
                || id == WALLPAPER_PATH
                || id == startup::ST_MUMU_PATH
                || id == startup::ST_BRIDGE_INDEX
            {
                10.0
            } else if id == DETAIL_BODY {
                0.0 // Already inset inside the task card.
            } else if id == LOG || id == SORTIE_CHAPTER || id == SORTIE_STAGE {
                8.0
            } else {
                12.0
            };
            let m = (margin * s).round() as isize;
            SendMessageW(
                hwnd,
                EM_SETMARGINS_RAW,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                (m << 16) | m,
            );
        }
    }

    unsafe fn on_dpi_changed(&self, wp: WPARAM, suggested: *const RECT) {
        let dpi = (((wp >> 16) & 0xFFFF) as u32).max(96);
        let scale = dpi as f32 / 96.0;
        let old = self.fonts.replace(Fonts::new(scale));
        self.scale.set(scale);
        old.delete();
        set_ui_scale(scale);
        self.apply_fonts();
        self.apply_metrics();
        if let Some(rect) = suggested.as_ref() {
            if rect.right > rect.left && rect.bottom > rect.top {
                SetWindowPos(
                    self.hwnd,
                    ptr::null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.layout();
        InvalidateRect(self.hwnd, ptr::null(), 1);
    }

    unsafe fn create_controls(&self) -> Result<(), String> {
        let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
        let port_combo = WS_TABSTOP
            | WS_VSCROLL
            | WS_CLIPCHILDREN
            | (CBS_DROPDOWN | CBS_AUTOHSCROLL | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32;
        let dropdown = WS_TABSTOP
            | WS_VSCROLL
            | (CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32;
        let button = WS_TABSTOP | BS_OWNERDRAW_RAW;
        let list = WS_TABSTOP
            | WS_VSCROLL
            | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32;
        let memo = (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_TABSTOP;
        let items = [
            (NAV_TITLE, w!("STATIC"), "设置分类", 0),
            (NAV_CONNECTION, w!("BUTTON"), "连接设置", button),
            (NAV_WALLPAPER, w!("BUTTON"), "界面壁纸", button),
            (NAV_UPDATES, w!("BUTTON"), "更新", button),
            (NAV_HELP, w!("BUTTON"), "使用说明", button),
            (UPDATES_TITLE, w!("STATIC"), "更新", 0),
            (PROGRAM_TITLE, w!("STATIC"), "", 0),
            (PROGRAM_DESC, w!("STATIC"), "更新 MaaXXL 的功能与界面。新版单独保存，保留原程序和设置。", 0),
            (PROGRAM_STATUS, w!("STATIC"), "尚未检查程序更新", SS_NOPREFIX),
            (PROGRAM_CHECK, w!("BUTTON"), "检查更新", button),
            (PROGRAM_LOCAL, w!("BUTTON"), "选择本地包", button),
            (PROGRAM_APPLY, w!("BUTTON"), "下载新版", button),
            (RESOURCES_TITLE, w!("STATIC"), "", 0),
            (RESOURCES_DESC, w!("STATIC"), "更新用于定位按钮和界面的图像模板。重启 MaaXXL 后生效，不改动游戏文件。", 0),
            (RESOURCES_STATUS, w!("STATIC"), "尚未检查资源更新", SS_NOPREFIX),
            (RESOURCES_CHECK, w!("BUTTON"), "检查更新", button),
            (RESOURCES_LOCAL, w!("BUTTON"), "选择本地包", button),
            (RESOURCES_APPLY, w!("BUTTON"), "下载资源", button),
            (RESTORE_RESOURCES, w!("BUTTON"), "恢复内置资源", button),
            (CONNECTION_STATUS, w!("STATIC"), "请确认 ADB 路径后刷新设备列表。", SS_NOPREFIX),
            (WALLPAPER_TITLE, w!("STATIC"), "界面壁纸", 0),
            (AUTO_DETECT, w!("BUTTON"), "自动检测连接", button),
            (PATH, w!("EDIT"), "", edit),
            (PORT, w!("COMBOBOX"), "", port_combo),
            (CONNECT, w!("BUTTON"), "连接端口", button),
            (REFRESH, w!("BUTTON"), "刷新", button),
            (DIAGNOSE, w!("BUTTON"), "诊断", button),
            (CLEAR, w!("BUTTON"), "清空日志", button),
            (INSTANCE, w!("COMBOBOX"), "", dropdown),
            (APP_LABEL, w!("STATIC"), "应用", 0),
            (APPLICATION, w!("COMBOBOX"), "", dropdown),
            (ROLE_LABEL, w!("STATIC"), "账号", 0),
            (ROLE, w!("COMBOBOX"), "", dropdown),
            (DEVICES, w!("LISTBOX"), "", list),
            (LOG, w!("EDIT"), "", memo),
            (BROWSE, w!("BUTTON"), "选择", button),
            (HEADER, w!("STATIC"), "MaaXXL", 0),
            (RUN_STATUS, w!("STATIC"), "", SS_NOPREFIX),
            (PATH_LABEL, w!("STATIC"), "ADB 路径", 0),
            (PORT_LABEL, w!("STATIC"), "连接地址", 0),
            (REPORT_TITLE, w!("STATIC"), "运行日志", 0),
            (LOGIN, w!("BUTTON"), "运行所选任务（0）", button),
            (TAB_DAILY, w!("BUTTON"), "日常", button),
            (TAB_BATTLE, w!("BUTTON"), "一键功能", button),
            (TAB_TOOLS, w!("BUTTON"), "工具", button),
            (TAB_SETTINGS, w!("BUTTON"), "设置", button),
            (BATTLE_TITLE, w!("STATIC"), "一键功能", 0),
            (
                BATTLE_HINT,
                w!("STATIC"),
                "培欲只结算契合度。普通主线自动跳过剧情，每战消耗 10 体力，不补体力。",
                SS_NOPREFIX,
            ),
            (BATTLE_DETAIL, w!("EDIT"), "", memo),
            (QUICK_PET, w!("BUTTON"), "一键培欲", button),
            (QUICK_STORY, w!("BUTTON"), "一键过主线", button),
            (QUICK_STOP, w!("BUTTON"), "停止推图", button),
            (INFO_START, w!("BUTTON"), "开始识别", button),
            (INFO_TITLE, w!("STATIC"), "伙伴识别", SS_NOPREFIX),
            (INFO_HELP, w!("STATIC"), "", SS_NOPREFIX),
            (INFO_OUTFITS, w!("BUTTON"), "伙伴识别", button),
            (INFO_ITEMS, w!("BUTTON"), "背包识别", button),
            (INFO_CURRENT, w!("BUTTON"), "仅读当前项", button),
            (INFO_STOP, w!("BUTTON"), "停止识别", button),
            (INFO_CLEAR, w!("BUTTON"), "清空记录", button),
            (INFO_STATUS, w!("STATIC"), "", SS_NOPREFIX),
            (UPDATE_NAME,w!("EDIT"),"",edit|WS_BORDER),
            (NAME_CAPTION,w!("STATIC"),"组件名称",SS_NOPREFIX),
            (UPDATE_GENERAL,w!("BUTTON"),"常规设置",button),
            (UPDATE_ADV,w!("BUTTON"),"高级设置",button),
            (UPDATE_RUN,w!("BUTTON"),"仅运行此任务",button),
            (ONLY,w!("BUTTON"),"仅识别指定伙伴",button),
            (NAMES,w!("EDIT"),"",edit|WS_BORDER),
            (RANGE_HINT,w!("STATIC"),"多个姓名用顿号分隔，也可从工具页加入",SS_NOPREFIX),
            (SKILLS,w!("BUTTON"),"技能等级",button),
            (RUNES,w!("BUTTON"),"符文进度",button),
            (BAG_CAPTION,w!("STATIC"),"背包范围 · 可多选",SS_NOPREFIX),
            (CONSUMABLE,w!("BUTTON"),"消耗品",button),
            (MATERIAL,w!("BUTTON"),"素材",button),
            (FRAGMENT,w!("BUTTON"),"伙伴碎片",button),
            (CHECK_UPDATE, w!("BUTTON"), "更新数据", button),
            (UPDATE_ROLES, w!("BUTTON"), "伙伴识别", button),
            (UPDATE_BAG, w!("BUTTON"), "背包识别", button),
            (INFO_RESULTS,w!("EDIT"),"",memo),
            (CHECK_LOGIN, w!("BUTTON"), "登录", button),
            (CHECK_GUILD, w!("BUTTON"), "公会", button),
            (CHECK_PET, w!("BUTTON"), "培欲", button),
            (CHECK_SORTIE, w!("BUTTON"), "出击", button),
            (CHECK_WORK, w!("BUTTON"), "打工", button),
            (CHECK_SUMMON, w!("BUTTON"), "召唤", button),
            (CHECK_QUEST, w!("BUTTON"), "任务", button),
            (CHECK_MARKET, w!("BUTTON"), "市集", button),
            (CHECK_SAUSAGE, w!("BUTTON"), "香肠伯", button),
            (OPT_SILVER_20, w!("BUTTON"), "20%OFF 银酒铃", button),
            (OPT_SILVER_50, w!("BUTTON"), "50%OFF 银酒铃", button),
            (OPT_GOLD_20, w!("BUTTON"), "20%OFF 金酒铃", button),
            (OPT_GOLD_50, w!("BUTTON"), "50%OFF 金酒铃", button),
            (OPT_COIN_SILVER, w!("BUTTON"), "金币 银酒铃", button),
            (OPT_COIN_GOLD, w!("BUTTON"), "金币 金酒铃", button),
            (ADD_TASK, w!("COMBOBOX"), "", dropdown),
            (PANEL_SCROLL,w!("SCROLLBAR"),"任务设置滚动条",WS_TABSTOP | SBS_VERT as u32),
            (TASK_SCROLL, w!("SCROLLBAR"), "任务列表滚动条", WS_TABSTOP | SBS_VERT as u32),
            (ALL, w!("BUTTON"), "全选", button),
            (NONE, w!("BUTTON"), "清空", button),
            (DONE_LABEL, w!("COMBOBOX"), "", dropdown),
            (TASKS_TITLE, w!("STATIC"), "任务列表", 0),
            (PANEL_TITLE, w!("STATIC"), "任务设置 · 登录", 0),
            (PANEL_DESC, w!("STATIC"), STARTUP_DESC, SS_NOPREFIX),
            (DEV_LABEL, w!("STATIC"), "执行设备", 0),
            (SETTINGS_TITLE, w!("STATIC"), "连接设置", 0),
            (SETTINGS_HELP_TITLE, w!("STATIC"), "使用说明", 0),
            (
                SETTINGS_HELP,
                w!("EDIT"),
                "1. 在 MuMu 中开启本机 ADB 调试。\r\n2. 在“连接设置”中开启自动检测，或手动选择 adb.exe。\r\n3. 选择已启动的 MuMu 或列表中的设备。若装有多个 XXL 应用，请选定一个，再标记大号或小号。标记仅存本机，不会切换账号。关闭自动检测后可手动刷新或填写端口连接。\r\n4. 在“日常”页点“登录”核对设备。点任务名查看详情，点左侧方框勾选。点行尾“×”可从列表移除任务，用列表下方的圆圈加号“添加任务”加回，加回后须重新勾选。列表较长时可用滚轮或滚动条滚动。按住任务名上下拖动可调整列表顺序（运行顺序与列表一致），拖动时按 Esc 取消；点圆圈加号“添加任务”添加任务（加回后排在末尾并须重新勾选）。键盘可用回车查看、空格勾选。确认后点击左下角“运行所选任务”，按列表从上到下执行，任一失败即停；市集付费项按需勾选，召唤与香肠伯仅用每日免费次数；公会已加入时只确认每日免费签到收据并领取一次达标档位奖励，未加入或入口无响应时跳过公会并继续后续任务（不自动加入/申请/创建），不许愿、不捐献、不参与公会战。\r\n5. “仅运行出击”只执行当前出击。请先选择模式与关卡（主线普通刷升级材料、困难刷角色碎片，留空自动选已解锁关卡；支线刷果冻工坊 LV1；活动速通「出包-4」）。\r\n6. 登录遇平台会员登录表单、滑块验证或已登入提示会报错暂停，请先在模拟器中手动登录后重试。\r\n7. 运行时锁定设备和任务设置。清空日常页右侧的日志不影响执行，底栏仍显示本轮进度。\r\n8. 日常列表下方的“完成后”只对本轮“运行所选任务”生效，全部成功后执行一次。默认停在游戏大厅。关闭游戏只针对所选模拟器中的所选应用。熄屏、关机都针对电脑。关机前有 30 秒可点击左下角“取消电脑关机”。",
                memo,
            ),
            (DETAIL_BODY, w!("EDIT"), "", memo),
            (
                DEV_EMPTY,
                w!("STATIC"),
                "未发现设备，点击“刷新”重试",
                0x0001 | 0x0200 | SS_NOPREFIX, // SS_CENTER | SS_CENTERIMAGE
            ),
            (SORTIE_MODE_STORY, w!("BUTTON"), "主线", button),
            (SORTIE_MODE_SIDE, w!("BUTTON"), "支线", button),
            (SORTIE_MODE_ACTIVITY, w!("BUTTON"), "活动", button),
            (SORTIE_MODE_CHALLENGE, w!("BUTTON"), "挑战", button),
            (SORTIE_ACTION, w!("BUTTON"), "仅运行出击", button),
            (SORTIE_DIFF_NORMAL, w!("BUTTON"), "普通 · 升级材料", button),
            (SORTIE_DIFF_HARD, w!("BUTTON"), "困难 · 角色碎片", button),
            (SORTIE_TARGET_CAPTION, w!("STATIC"), "指定关卡：左为章节，右为关卡（都留空自动）", SS_NOPREFIX),
            (SORTIE_CHAPTER, w!("EDIT"), "", edit | WS_BORDER),
            (SORTIE_STAGE, w!("EDIT"), "", edit | WS_BORDER),
            (WALLPAPER_LABEL, w!("STATIC"), "当前使用默认背景", SS_NOPREFIX),
            (WALLPAPER_PATH, w!("EDIT"), "", edit | ES_READONLY as u32),
            (WALLPAPER_BROWSE, w!("BUTTON"), "选择图片", button),
            (WALLPAPER_CLEAR, w!("BUTTON"), "恢复默认", button),
            (OPACITY_LABEL, w!("STATIC"), "UI 透明度", SS_NOPREFIX),
            (OPACITY_OPAQUE, w!("BUTTON"), "不透明", button),
            (OPACITY_LIGHT, w!("BUTTON"), "25%", button),
            (OPACITY_MEDIUM, w!("BUTTON"), "50%", button),
            (OPACITY_HIGH, w!("BUTTON"), "75%", button),
            (startup::ST_HINT, w!("STATIC"), "", SS_NOPREFIX),
            (startup::ST_TAB_GENERAL, w!("BUTTON"), "常规设置", button),
            (startup::ST_TAB_ADVANCED, w!("BUTTON"), "高级设置", button),
            (startup::ST_CLIENT_LABEL, w!("STATIC"), "客户端类型", 0),
            (startup::ST_CLIENT, w!("COMBOBOX"), "", dropdown),
            (startup::ST_LAUNCH, w!("BUTTON"), "启动客户端", button),
            (startup::ST_PROFILE_LABEL, w!("STATIC"), "连接配置", 0),
            (startup::ST_PROFILE, w!("COMBOBOX"), "", dropdown),
            (startup::ST_TOUCH_LABEL, w!("STATIC"), "触控模式", 0),
            (startup::ST_TOUCH, w!("COMBOBOX"), "", dropdown),
            (startup::ST_ENHANCE, w!("BUTTON"), "启用 MuMu 截屏增强", button),
            (startup::ST_MUMU_LABEL, w!("STATIC"), "MuMu 安装路径", 0),
            (startup::ST_MUMU_PATH, w!("EDIT"), "", edit),
            (startup::ST_MUMU_BROWSE, w!("BUTTON"), "选择", button),
            (startup::ST_BRIDGE, w!("BUTTON"), "MuMu 网络桥接模式", button),
            (startup::ST_BRIDGE_LABEL, w!("STATIC"), "网桥实例序号", 0),
            (startup::ST_BRIDGE_INDEX, w!("EDIT"), "", edit),
            (startup::ST_SCREENSHOT, w!("BUTTON"), "截图测试", button),
            (startup::ST_REPORT, w!("BUTTON"), "作战日报", button),
            (startup::ST_STATUS, w!("STATIC"), "就绪。", SS_NOPREFIX),
            (startup::ST_MUMU_HINT, w!("STATIC"), "", SS_NOPREFIX),
        ];
        let extra = TASK_CONTROLS[BASE_CONTROLS.len()..]
            .iter()
            .map(|&id| (id, w!("BUTTON"), "更新数据", button));
        let remove = (0..COUNT)
            .map(remove_id)
            .map(|id| (id, w!("BUTTON"), "移除", button));
        for (id, class, text, style) in items.into_iter().chain(remove).chain(extra) {
            let child = CreateWindowExW(
                0,
                class,
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                self.hwnd,
                id as _,
                GetModuleHandleW(ptr::null()),
                ptr::null(),
            );
            if child.is_null() {
                return Err("无法创建窗口控件。".into());
            }
            // Class pointers from w! are not guaranteed to share an address across call sites.
            if style == button
                || matches!(
                    id,
                    PORT | ADD_TASK | INSTANCE | APPLICATION | ROLE | DONE_LABEL
                )
                || startup::STARTUP_COMBOS.contains(&id)
            {
                self.attach_widget(child, id);
            }
        }
        self.apply_fonts();
        self.apply_metrics();
        self.init_startup();
        for (id, n) in [(UPDATE_NAME, 32), (NAMES, 4096)] {
            SendMessageW(self.control(id), 0xc5, n, 0);
        }
        self.set(
            AUTO_DETECT,
            if self.tab.get() == PAGE_DAILY {
                "自动检测连接"
            } else {
                "自动检测 MuMu"
            },
        );
        self.init_picker();
        self.init_completion()?;
        self.init_updates();
        for (i, task) in TASKS.iter().enumerate() {
            self.set(REMOVE_TASK + i, &format!("移除{}", task.name));
        }
        self.refresh_add_task();
        self.task_tooltips();
        SendMessageW(self.control(CHECK_LOGIN), BM_SETCHECK, BST_CHECKED, 0);
        let auto = load_auto_detect();
        set_check_state(AUTO_DETECT, auto);
        let suggested = if auto {
            find_adb()
        } else {
            maa_xxl::adb::find_manual_adb().or_else(find_adb)
        };
        if let Some(path) = suggested {
            self.set(PATH, &path.to_string_lossy());
        }
        self.refresh_sortie_detail();
        self.enable_actions();
        Ok(())
    }

    unsafe fn show(&self, id: usize, visible: bool) {
        let hwnd = self.control(id);
        if !hwnd.is_null() {
            let mut cache = self.visible_controls.get();
            if cache[id] != visible {
                cache[id] = visible;
                self.visible_controls.set(cache);
                let flags = SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOREDRAW
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    };
                SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, flags);
                if visible {
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
            }
        }
    }

    unsafe fn visibility(&self) -> [bool; CONTROL_LIMIT] {
        let mut visible = [false; CONTROL_LIMIT];
        // The native title bar already names the application.
        visible[RUN_STATUS] = true;
        for id in TABS {
            visible[id] = true;
        }
        visible[LOGIN] = true;
        if self.tab.get() == PAGE_DAILY {
            visible[REPORT_TITLE] = true;
            visible[LOG] = true;
            visible[CLEAR] = true;
            visible[TASKS_TITLE] = true;
            visible[ADD_TASK] = true;
            visible[TASK_SCROLL] = self.daily.overflow() > 0;
            for index in self.daily.visible_rows() {
                visible[TASK_CONTROLS[index]] = true;
                visible[remove_id(index)] = true;
            }
            visible[DONE_LABEL] = true;
            visible[ALL] = true;
            visible[NONE] = true;
            visible[PANEL_TITLE] = true;
            visible[PANEL_DESC] = true;
            if self.focus_task.get() == 0 {
                for id in [
                    startup::ST_HINT,
                    startup::ST_TAB_GENERAL,
                    startup::ST_TAB_ADVANCED,
                    startup::ST_SCREENSHOT,
                    startup::ST_REPORT,
                    startup::ST_STATUS,
                    startup::ST_CLIENT_LABEL,
                    startup::ST_CLIENT,
                    startup::ST_LAUNCH,
                    AUTO_DETECT,
                    startup::ST_PROFILE_LABEL,
                    startup::ST_PROFILE,
                    PATH_LABEL,
                    PATH,
                    BROWSE,
                    PORT_LABEL,
                    PORT,
                    CONNECT,
                    REFRESH,
                    startup::ST_TOUCH_LABEL,
                    startup::ST_TOUCH,
                    startup::ST_ENHANCE,
                    startup::ST_MUMU_LABEL,
                    startup::ST_MUMU_PATH,
                    startup::ST_MUMU_BROWSE,
                    startup::ST_BRIDGE,
                    startup::ST_BRIDGE_LABEL,
                    startup::ST_BRIDGE_INDEX,
                    startup::ST_MUMU_HINT,
                ] {
                    visible[id] = true;
                }
            } else if self.focus_task.get() != NO_TASK {
                visible[DETAIL_BODY] = true;
                if update_slot(self.focus_task.get()) {
                    self.update_controls(&mut visible);
                }
                if self.focus_task.get() == 7 {
                    for id in MARKET_OPTION_IDS {
                        visible[id] = true;
                    }
                }
                if self.focus_task.get() == 3 {
                    for id in SORTIE_MODE_CONTROLS {
                        visible[id] = true;
                    }
                    visible[SORTIE_ACTION] = true;
                    if self.sortie_mode.get() == SortieMode::Story {
                        for id in SORTIE_DIFF_CONTROLS {
                            visible[id] = true;
                        }
                        for id in SORTIE_TARGET_CONTROLS {
                            visible[id] = true;
                        }
                    }
                }
            }
        } else if self.tab.get() == PAGE_BATTLE {
            visible[BATTLE_TITLE] = true;
            visible[BATTLE_HINT] = true;
            visible[BATTLE_DETAIL] = true;
            for id in QUICK_ACTIONS {
                visible[id] = true;
            }
            for id in SORTIE_MODE_CONTROLS {
                visible[id] = true;
            }
            visible[SORTIE_ACTION] = true;
            if self.sortie_mode.get() == SortieMode::Story {
                for id in SORTIE_DIFF_CONTROLS {
                    visible[id] = true;
                }
                for id in SORTIE_TARGET_CONTROLS {
                    visible[id] = true;
                }
            }
        } else if self.tab.get() == PAGE_TOOLS {
            for id in INFO_TABS.into_iter().chain(INFO_CONTROLS) {
                visible[id] = true;
            }
            visible[LOGIN] = self.shutdown.active();
        } else {
            visible[NAV_TITLE] = true;
            for id in SETTINGS_NAV {
                visible[id] = true;
            }
            let content: &[usize] = match self.settings_section.get() {
                NAV_WALLPAPER => &[
                    WALLPAPER_TITLE,
                    WALLPAPER_LABEL,
                    WALLPAPER_PATH,
                    WALLPAPER_BROWSE,
                    WALLPAPER_CLEAR,
                    OPACITY_LABEL,
                    OPACITY_OPAQUE,
                    OPACITY_LIGHT,
                    OPACITY_MEDIUM,
                    OPACITY_HIGH,
                ],
                NAV_UPDATES => update_page::CONTENT,
                NAV_HELP => &[SETTINGS_HELP_TITLE, SETTINGS_HELP],
                _ => &[
                    SETTINGS_TITLE,
                    AUTO_DETECT,
                    PATH_LABEL,
                    PATH,
                    BROWSE,
                    PORT_LABEL,
                    PORT,
                    CONNECT,
                    REFRESH,
                    DIAGNOSE,
                    CONNECTION_STATUS,
                    DEV_LABEL,
                    DEVICES,
                ],
            };
            for &id in content {
                visible[id] = true;
            }
            visible[DEV_EMPTY] = visible[DEVICES] && self.devices.borrow().is_empty();
        }
        for id in [INSTANCE, APP_LABEL, APPLICATION, ROLE_LABEL, ROLE] {
            visible[id] = visible[DEVICES];
        }
        if self.tab.get() == PAGE_DAILY {
            if (1..UPDATE_INDEX).contains(&self.focus_task.get()) {
                visible[UPDATE_GENERAL] = true;
                visible[UPDATE_ADV] = true;
            }
            self.limit_settings(&mut visible);
        }
        visible
    }

    unsafe fn hide_for_layout(&self) {
        let visible = self.visibility();
        let mut pending = Vec::new();
        {
            let mut cache = self.visible_controls.get();
            for (id, &is_visible) in visible.iter().enumerate().skip(100) {
                if cache[id] && !is_visible {
                    cache[id] = false;
                    let hwnd = self.control(id);
                    if !hwnd.is_null() {
                        pending.push(hwnd);
                    }
                }
            }
            self.visible_controls.set(cache);
        }
        if pending.is_empty() {
            return;
        }
        let flags =
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_HIDEWINDOW;
        let mut hdwp = BeginDeferWindowPos(pending.len() as i32);
        if !hdwp.is_null() {
            for &hwnd in &pending {
                hdwp = DeferWindowPos(hdwp, hwnd, ptr::null_mut(), 0, 0, 0, 0, flags);
                if hdwp.is_null() {
                    break;
                }
            }
        }
        if hdwp.is_null() || EndDeferWindowPos(hdwp) == 0 {
            for &hwnd in &pending {
                SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, flags);
            }
        }
    }

    unsafe fn apply_visibility(&self) {
        let visible = self.visibility();
        let mut pending = Vec::new();
        {
            let mut cache = self.visible_controls.get();
            for (id, &is_visible) in visible.iter().enumerate().skip(100) {
                if cache[id] != is_visible {
                    cache[id] = is_visible;
                    let hwnd = self.control(id);
                    if !hwnd.is_null() {
                        pending.push((hwnd, is_visible));
                    }
                }
            }
            self.visible_controls.set(cache);
        }
        if !pending.is_empty() {
            let flags = |visible: bool| {
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOREDRAW
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    }
            };
            let mut hdwp = BeginDeferWindowPos(pending.len() as i32);
            if !hdwp.is_null() {
                for &(hwnd, is_visible) in &pending {
                    hdwp =
                        DeferWindowPos(hdwp, hwnd, ptr::null_mut(), 0, 0, 0, 0, flags(is_visible));
                    if hdwp.is_null() {
                        break;
                    }
                }
            }
            if hdwp.is_null() || EndDeferWindowPos(hdwp) == 0 {
                for &(hwnd, is_visible) in &pending {
                    SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, flags(is_visible));
                }
            }
            for &(hwnd, is_visible) in &pending {
                if is_visible {
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
            }
        }
    }

    unsafe fn set_tab(&self, tab: u8) {
        let previous = self.tab.get();
        self.tab.set(tab.min(PAGE_SETTINGS));
        self.set(
            AUTO_DETECT,
            if self.tab.get() == PAGE_DAILY {
                "自动检测连接"
            } else {
                "自动检测 MuMu"
            },
        );
        if self.tab.get() == PAGE_BATTLE {
            self.refresh_sortie_detail();
        }
        for id in TABS {
            if id == tab_id(previous) || id == tab_id(self.tab.get()) {
                InvalidateRect(self.control(id), ptr::null(), 0);
            }
        }
        InvalidateRect(self.control(AUTO_DETECT), ptr::null(), 1);
        self.layout();
        self.enable_actions();
    }

    unsafe fn sortie_target_desc(&self) -> String {
        match parse_story_target(&self.text(SORTIE_CHAPTER), &self.text(SORTIE_STAGE)) {
            Ok(Some(target)) => format!("{}-{}", target.chapter, target.stage),
            Ok(None) => "自动（最上方已解锁的三星战斗关卡）".to_string(),
            Err(_) => "输入未完成或无效（请同时填写有效的章节与关卡，或都留空）".to_string(),
        }
    }

    unsafe fn refresh_sortie_detail(&self) {
        let desc = self.sortie_target_desc();
        let detail = sortie_detail(self.sortie_mode.get(), self.sortie_difficulty.get(), &desc);
        let status = self.quick_status.borrow();
        if status.is_empty() {
            self.set(BATTLE_DETAIL, &detail);
        } else {
            self.set(BATTLE_DETAIL, &format!("{status}\r\n\r\n{detail}"));
        }
        if self.focus_task.get() == 3 {
            self.set(DETAIL_BODY, &detail);
        }
    }

    unsafe fn sortie_settings(&self) -> Result<SortieSettings, String> {
        let mode = self.sortie_mode.get();
        let story_difficulty = if mode == SortieMode::Story {
            self.sortie_difficulty.get()
        } else {
            StoryDifficulty::Normal
        };
        let story_target = if mode == SortieMode::Story {
            parse_story_target(&self.text(SORTIE_CHAPTER), &self.text(SORTIE_STAGE))?
        } else {
            None
        };
        Ok(SortieSettings {
            mode,
            story_difficulty,
            story_target,
        })
    }

    unsafe fn set_focus_task(&self, index: usize) {
        let previous = self.focus_task.get();
        if index == NO_TASK {
            self.focus_task.set(NO_TASK);
            self.set(PANEL_TITLE, "任务列表为空");
            self.set(
                PANEL_DESC,
                "点左侧圆圈加号“添加任务”，选择缺失的任务加入列表，再勾选本次要运行的项目。",
            );
            self.invalidate_task_row(previous);
            self.layout();
            self.enable_actions();
            return;
        }
        if !self.daily.includes(index) {
            return;
        }
        self.invalidate_task_row(previous);
        if previous != index {
            self.viewport.reset();
            self.config.advanced.set(false);
        }
        self.focus_task.set(index);
        let task = &TASKS[index.min(UPDATE_INDEX)];
        self.set(PANEL_TITLE, &format!("任务设置 · {}", self.row_name(index)));
        self.set(PANEL_DESC, task.desc);
        if index > 0 {
            if update_slot(index) {
                self.show_update(index);
            } else if index == 1 {
                self.set(DETAIL_BODY, GUILD_NOTE);
            } else if index == 6 {
                self.set(DETAIL_BODY, QUEST_NOTE);
            } else if index == 8 {
                self.set(DETAIL_BODY, SAUSAGE_NOTE);
            } else if index == 4 {
                self.set(DETAIL_BODY, WORK_NOTE);
            } else if index == 7 {
                self.set(DETAIL_BODY, MARKET_NOTE);
            } else if index == 5 {
                self.set(DETAIL_BODY, SUMMON_NOTE);
            } else if index == 3 {
                self.refresh_sortie_detail();
            } else if index == 2 {
                self.set(DETAIL_BODY, "只结算全部已配置房间的契合度，不进房、不抽牌、不消耗 PLAY。\r\n\r\n可领取时只点一次，按钮置灰时直接跳过。确认回到大厅后才会继续下一项任务。结果不明时停止，请人工核实。\r\n\r\n仅首次进入培欲的教程提供一次免费体验，之后没有每日赠送。遇到教程请手动完成。");
            } else {
                self.set(DETAIL_BODY, &detail_text(task));
            }
        }
        if previous != index {
            InvalidateRect(self.control(TASK_CONTROLS[index]), ptr::null(), 0);
        }
        self.layout();
        self.enable_actions();
    }

    unsafe fn invalidate_task_row(&self, index: usize) {
        if index >= TASK_CONTROLS.len() {
            return;
        }
        if self.visible_controls.get()[TASK_CONTROLS[index]] {
            InvalidateRect(self.control(TASK_CONTROLS[index]), ptr::null(), 0);
        }
        if self.visible_controls.get()[remove_id(index)] {
            InvalidateRect(self.control(remove_id(index)), ptr::null(), 0);
        }
    }

    unsafe fn client_size(&self) -> (i32, i32) {
        let mut rc = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rc);
        set_ui_scale(self.scale.get());
        let s = self.scale.get();
        let w = ((rc.right as f32 / s).round() as i32).max(1040);
        let h = ((rc.bottom as f32 / s).round() as i32).max(640);
        (w, h)
    }

    unsafe fn layout(&self) {
        LAYOUT_BUSY.with(|v| v.set(v.get() + 1));
        let (w, h) = self.client_size();
        let geo = Geometry::new(w, h);
        self.daily.resize(&geo);
        self.size_settings(&geo);
        self.hide_for_layout();
        self.place_topbar(w);
        self.place(LOGIN, geo.login);
        self.place(
            RUN_STATUS,
            B4 {
                x: geo.middle.x + 22,
                y: geo.footer_y + 8,
                w: geo.right.right() - geo.middle.x - 22,
                h: 44,
            },
        );
        match self.tab.get() {
            PAGE_DAILY => self.layout_daily(w, h),
            PAGE_BATTLE => self.layout_battle(w, h),
            PAGE_TOOLS => self.layout_info(geo.tools_card()),
            _ => self.layout_settings(w, h),
        }
        self.flush_moves();
        self.apply_visibility();
        InvalidateRect(self.hwnd, ptr::null(), 0);
        LAYOUT_BUSY.with(|v| v.set(v.get().saturating_sub(1)));
    }

    unsafe fn move_control(&self, id: usize, x: i32, y: i32, w: i32, h: i32) {
        let rect = [x, y, w.max(1), h.max(1)];
        let mut cache = self.placed.borrow_mut();
        if cache.get(id).copied().flatten() == Some(rect) {
            return;
        }
        if cache.len() <= id {
            cache.resize(id + 1, None);
        }
        cache[id] = Some(rect);
        let hwnd = self.control(id);
        self.pending_moves.borrow_mut().push((id, hwnd, rect));
    }

    unsafe fn flush_moves(&self) {
        let moves = mem::take(&mut *self.pending_moves.borrow_mut());
        if moves.is_empty() {
            return;
        }
        let future = self.visibility();
        let mut active = Vec::new();
        {
            let mut placed = self.placed.borrow_mut();
            for m in moves {
                if future[m.0] {
                    active.push(m);
                } else if placed.len() > m.0 {
                    placed[m.0] = None;
                }
            }
        }
        let moves = active;
        if moves.is_empty() {
            return;
        }
        let mut visible = self.visible_controls.get();
        let mut hide = Vec::new();
        for &(id, hwnd, _) in &moves {
            if visible[id] {
                visible[id] = false;
                hide.push(hwnd);
            }
        }
        self.visible_controls.set(visible);
        if !hide.is_empty() {
            let hide_flags = SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_NOREDRAW
                | SWP_HIDEWINDOW;
            let mut hdwp = BeginDeferWindowPos(hide.len() as i32);
            if !hdwp.is_null() {
                for &hwnd in &hide {
                    hdwp = DeferWindowPos(hdwp, hwnd, ptr::null_mut(), 0, 0, 0, 0, hide_flags);
                    if hdwp.is_null() {
                        break;
                    }
                }
            }
            if hdwp.is_null() || EndDeferWindowPos(hdwp) == 0 {
                for &hwnd in &hide {
                    SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, hide_flags);
                }
            }
        }
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
        let mut hdwp = BeginDeferWindowPos(moves.len() as i32);
        if !hdwp.is_null() {
            for &(_, hwnd, r) in &moves {
                hdwp = DeferWindowPos(hdwp, hwnd, ptr::null_mut(), r[0], r[1], r[2], r[3], flags);
                if hdwp.is_null() {
                    break;
                }
            }
        }
        if hdwp.is_null() || EndDeferWindowPos(hdwp) == 0 {
            for &(_, hwnd, r) in &moves {
                SetWindowPos(hwnd, ptr::null_mut(), r[0], r[1], r[2], r[3], flags);
            }
        }
    }

    fn startup_panel_active(&self) -> bool {
        self.tab.get() == PAGE_DAILY && self.focus_task.get() == 0
    }

    unsafe fn place(&self, id: usize, b: B4) {
        self.move_control(id, sp(b.x), sp(b.y), sp(b.w), sp(b.h));
    }

    unsafe fn place_port(&self, field: B4) {
        // An editable combo's requested height includes the popup. Center its
        // actual closed height and measure the prefix with the same font.
        let combo = self.control(PORT);
        let dc = GetDC(self.hwnd);
        let prefix = text_width(dc, PORT_PREFIX, self.fonts().regular);
        ReleaseDC(self.hwnd, dc);
        let mut rc = mem::zeroed::<RECT>();
        GetWindowRect(combo, &mut rc);
        let x = field.x + FIELD_PAD + prefix;
        self.move_control(
            PORT,
            sp(x),
            sp(field.y) + (sp(field.h) - (rc.bottom - rc.top)) / 2,
            sp(field.right() - x - 10),
            sp(field.h) + 6 * sp(PORT_ROW),
        );
    }

    unsafe fn place_devices(&self, field: B4) {
        let list = field.inset(5, DEVICE_PAD);
        // Fractional DPI rounds each row separately. Match that physical height.
        let rows = list.h / DEVICE_ROW;
        let height = if list.h == rows * DEVICE_ROW {
            rows * sp(DEVICE_ROW)
        } else {
            sp(list.h)
        };
        self.move_control(DEVICES, sp(list.x), sp(list.y), sp(list.w), height);
        self.place(DEV_EMPTY, field.inset(12, (field.h - 24) / 2));
    }

    unsafe fn place_topbar(&self, w: i32) {
        let count = TABS.len() as i32;
        let width = (w - 48 - (count - 1) * 8) / count;
        for (i, id) in TABS.into_iter().enumerate() {
            self.place(
                id,
                B4 {
                    x: 24 + i as i32 * (width + 8),
                    y: 4,
                    w: width,
                    h: 46,
                },
            );
        }
    }

    fn battle_box(g: &Geometry) -> B4 {
        let card = g.set_card;
        let top = card.y + 88;
        B4 {
            x: card.x + 24,
            y: top,
            w: card.w - 48,
            h: (card.bottom() - 12 - top).max(160),
        }
    }

    unsafe fn layout_battle(&self, w: i32, h: i32) {
        let g = Geometry::new(w, h);
        let card = g.set_card;
        self.place(
            BATTLE_TITLE,
            B4 {
                x: card.x + 24,
                y: card.y + 16,
                w: card.w - 48,
                h: 26,
            },
        );
        self.place(
            BATTLE_HINT,
            B4 {
                x: card.x + 24,
                y: card.y + 46,
                w: card.w - 48,
                h: 20,
            },
        );
        let area = Self::battle_box(&g);
        let inner = area.inset(10, 10);
        let gap = 8;
        let mode_w = ((inner.w - gap * 3) / 4 - 1).max(48);
        let mode_h = 36;
        let stop_w = 114;
        let action_w = (inner.w - stop_w - 2 * gap) / 2;
        for (index, id) in QUICK_ACTIONS.iter().enumerate() {
            self.place(
                *id,
                B4 {
                    x: inner.x + index as i32 * (action_w + gap),
                    y: inner.y,
                    w: if *id == QUICK_STOP { stop_w } else { action_w },
                    h: 38,
                },
            );
        }
        let mode_y = inner.y + 56;
        for (i, id) in SORTIE_MODE_CONTROLS.iter().enumerate() {
            self.place(
                *id,
                B4 {
                    x: inner.x + (mode_w + gap) * i as i32,
                    y: mode_y,
                    w: mode_w,
                    h: mode_h,
                },
            );
        }
        let mut y = mode_y + mode_h + 10;
        if self.sortie_mode.get() == SortieMode::Story {
            let diff_w = ((inner.w - gap) / 2 - 1).max(60);
            for (i, id) in SORTIE_DIFF_CONTROLS.iter().enumerate() {
                self.place(
                    *id,
                    B4 {
                        x: inner.x + (diff_w + gap) * i as i32,
                        y,
                        w: diff_w,
                        h: 34,
                    },
                );
            }
            y += 34 + 10;
            self.place(
                SORTIE_TARGET_CAPTION,
                B4 {
                    x: inner.x,
                    y,
                    w: inner.w,
                    h: 18,
                },
            );
            y += 22;
            let field_w = ((inner.w - gap) / 2 - 1).max(60);
            self.place(
                SORTIE_CHAPTER,
                B4 {
                    x: inner.x,
                    y,
                    w: field_w,
                    h: 30,
                },
            );
            self.place(
                SORTIE_STAGE,
                B4 {
                    x: inner.x + field_w + gap,
                    y,
                    w: field_w,
                    h: 30,
                },
            );
            y += 30 + 10;
        }
        let action_y = y;
        self.place(
            SORTIE_ACTION,
            B4 {
                x: inner.x,
                y: action_y,
                w: 132,
                h: 38,
            },
        );
        let body_y = action_y + 38 + 12;
        self.place(
            BATTLE_DETAIL,
            B4 {
                x: inner.x,
                y: body_y,
                w: inner.w,
                h: (inner.bottom() - body_y - 10).max(80),
            },
        );
    }

    unsafe fn task_panel(&self, g: &Geometry) -> (B4, B4) {
        let width = g.middle.w - 44;
        let dc = GetDC(self.hwnd);
        let old = SelectObject(dc, self.fonts().regular);
        let mut bounds = RECT {
            right: sp(width),
            ..mem::zeroed()
        };
        let mut text = wide(&self.text(PANEL_DESC));
        let height = DrawTextW(
            dc,
            text.as_mut_ptr(),
            -1,
            &mut bounds,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL,
        );
        SelectObject(dc, old);
        ReleaseDC(self.hwnd, dc);
        let desc = B4 {
            x: g.middle.x + 22,
            y: g.panel_title_y + 32,
            w: width,
            h: (height as f32 / self.scale.get()).ceil() as i32,
        };
        let mut y = desc.bottom() + 12;
        if self.focus_task.get() == 0 {
            y = desc.bottom() + 8;
        }
        let h = g.middle.bottom() - 12 - y;
        (desc, B4 { y, h, ..desc })
    }

    unsafe fn layout_daily(&self, w: i32, h: i32) {
        let g = Geometry::new(w, h);
        self.layout_daily_list(&g);
        self.place(ALL, g.all);
        self.place(NONE, g.none);
        self.layout_completion(g.done_box);
        self.place(
            PANEL_TITLE,
            B4 {
                x: g.middle.x + 22,
                y: g.panel_title_y,
                w: g.middle.w - 44 - 76,
                h: 26,
            },
        );
        let (desc, content) = self.task_panel(&g);
        self.place(PANEL_DESC, desc);
        if self.focus_task.get() == 0 {
            self.layout_startup_panel(content);
        } else {
            let mut inner = content.inset(14, 10);
            if (1..UPDATE_INDEX).contains(&self.focus_task.get()) {
                let y = inner.bottom() - 28;
                self.place(
                    UPDATE_GENERAL,
                    B4 {
                        x: inner.x,
                        y,
                        w: 100,
                        h: 28,
                    },
                );
                self.place(
                    UPDATE_ADV,
                    B4 {
                        x: inner.x + 106,
                        y,
                        w: 100,
                        h: 28,
                    },
                );
                inner.h -= 38;
            }
            if update_slot(self.focus_task.get()) {
                self.layout_update(content.inset(14, 10));
            } else if self.focus_task.get() == 7 {
                // Reserve three option rows, then let the instructions use the rest.
                let note_h = (inner.h - 3 * 42).min(152);
                self.place(DETAIL_BODY, B4 { h: note_h, ..inner });
                let gap = 10;
                // Leave one logical pixel so per-edge DPI rounding never spills past DETAIL_BODY.
                let col_w = ((inner.w - gap) / 2 - 1).max(60);
                for (i, id) in MARKET_OPTION_IDS.iter().enumerate() {
                    let col = (i % 2) as i32;
                    let row = (i / 2) as i32;
                    self.place(
                        *id,
                        B4 {
                            x: inner.x + col * (col_w + gap),
                            y: inner.y + note_h + 8 + row * 42,
                            w: col_w,
                            h: 34,
                        },
                    );
                }
            } else if self.focus_task.get() == 3 {
                let gap = 8;
                let mode_w = ((inner.w - gap * 3) / 4 - 1).max(48);
                let mode_h = 36;
                let mode_y = inner.y;
                for (i, id) in SORTIE_MODE_CONTROLS.iter().enumerate() {
                    self.place(
                        *id,
                        B4 {
                            x: inner.x + (mode_w + gap) * i as i32,
                            y: mode_y,
                            w: mode_w,
                            h: mode_h,
                        },
                    );
                }
                let mut y = mode_y + mode_h + 10;
                if self.sortie_mode.get() == SortieMode::Story {
                    let diff_w = ((inner.w - gap) / 2 - 1).max(60);
                    for (i, id) in SORTIE_DIFF_CONTROLS.iter().enumerate() {
                        self.place(
                            *id,
                            B4 {
                                x: inner.x + (diff_w + gap) * i as i32,
                                y,
                                w: diff_w,
                                h: 34,
                            },
                        );
                    }
                    y += 34 + 10;
                    self.place(
                        SORTIE_TARGET_CAPTION,
                        B4 {
                            x: inner.x,
                            y,
                            w: inner.w,
                            h: 18,
                        },
                    );
                    y += 22;
                    let field_w = ((inner.w - gap) / 2 - 1).max(60);
                    self.place(
                        SORTIE_CHAPTER,
                        B4 {
                            x: inner.x,
                            y,
                            w: field_w,
                            h: 30,
                        },
                    );
                    self.place(
                        SORTIE_STAGE,
                        B4 {
                            x: inner.x + field_w + gap,
                            y,
                            w: field_w,
                            h: 30,
                        },
                    );
                    y += 30 + 10;
                }
                let action_y = y;
                self.place(
                    SORTIE_ACTION,
                    B4 {
                        x: inner.x,
                        y: action_y,
                        w: 132,
                        h: 38,
                    },
                );
                let body_y = action_y + 38 + 12;
                self.place(
                    DETAIL_BODY,
                    B4 {
                        x: inner.x,
                        y: body_y,
                        w: inner.w,
                        h: (inner.bottom() - body_y - 10).max(80),
                    },
                );
            } else {
                self.place(DETAIL_BODY, inner);
            }
        }
        self.place(
            REPORT_TITLE,
            B4 {
                x: g.right.x + 18,
                y: g.report_title_y,
                w: g.right.w - 200,
                h: 26,
            },
        );
        self.place(CLEAR, g.clear);
        self.place(LOG, g.log_box.inset(8, 8));
    }

    unsafe fn layout_settings(&self, w: i32, h: i32) {
        let g = Geometry::new(w, h);
        let card = g.set_card;
        self.place(
            NAV_TITLE,
            B4 {
                x: g.left.x + 18,
                y: g.left.y + 14,
                w: g.left.w - 36,
                h: 26,
            },
        );
        for (i, id) in SETTINGS_NAV.into_iter().enumerate() {
            self.place(
                id,
                B4 {
                    x: g.left.x + 12,
                    y: g.rows_y + 72 * i as i32,
                    w: g.left.w - 24,
                    h: 64,
                },
            );
        }
        let title = match self.settings_section.get() {
            NAV_UPDATES => UPDATES_TITLE,
            NAV_HELP => SETTINGS_HELP_TITLE,
            NAV_WALLPAPER => WALLPAPER_TITLE,
            _ => SETTINGS_TITLE,
        };
        self.place(
            title,
            B4 {
                x: card.x + 24,
                y: card.y + 16,
                w: card.w - if title == SETTINGS_TITLE { 232 } else { 48 },
                h: 26,
            },
        );
        match self.settings_section.get() {
            NAV_UPDATES => {
                self.place_updates(card);
                return;
            }
            NAV_HELP => {
                self.place(SETTINGS_HELP, g.help_body);
                return;
            }
            NAV_WALLPAPER => {
                self.place(
                    WALLPAPER_LABEL,
                    B4 {
                        x: card.x + 24,
                        y: card.y + 82,
                        w: card.w - 48,
                        h: 24,
                    },
                );
                self.place(WALLPAPER_PATH, g.set_wall_box.inset(10, 4));
                self.place(WALLPAPER_BROWSE, g.set_wall_browse);
                self.place(WALLPAPER_CLEAR, g.set_wall_clear);
                self.place(
                    OPACITY_LABEL,
                    B4 {
                        x: card.x + 24,
                        y: card.y + 156,
                        w: card.w - 48,
                        h: 24,
                    },
                );
                for (i, id) in OPACITY_BUTTONS.into_iter().enumerate() {
                    self.place(
                        id,
                        B4 {
                            x: card.x + 24 + i as i32 * 104,
                            y: card.y + 184,
                            w: 96,
                            h: 36,
                        },
                    );
                }
                return;
            }
            _ => {}
        }
        self.place(
            AUTO_DETECT,
            B4 {
                x: card.right() - 196,
                y: card.y + 14,
                w: 172,
                h: 30,
            },
        );
        self.place(
            PATH_LABEL,
            B4 {
                x: card.x + 24,
                y: card.y + 78,
                w: 200,
                h: 20,
            },
        );
        self.place(PATH, g.set_path_box.inset(10, 4));
        self.place(BROWSE, g.set_browse);
        self.place(
            PORT_LABEL,
            B4 {
                x: card.x + 24,
                y: card.y + 152,
                w: 200,
                h: 20,
            },
        );
        self.place_port(g.set_port_box);
        self.place(CONNECT, g.set_connect);
        self.place(REFRESH, g.set_refresh);
        self.place(DIAGNOSE, g.set_diagnose);
        self.place(
            CONNECTION_STATUS,
            B4 {
                x: card.x + 24,
                y: card.y + 222,
                w: card.w - 48,
                h: 44,
            },
        );
        self.place_picker(g.set_devices, false);
        self.place_devices(g.set_devices);
    }

    unsafe fn attach_widget(&self, child: HWND, id: usize) {
        let proc = if matches!(
            id,
            PORT | ADD_TASK | INSTANCE | APPLICATION | ROLE | DONE_LABEL
        ) || startup::STARTUP_COMBOS.contains(&id)
        {
            combo_proc
        } else {
            button_proc
        };
        let old = SetWindowLongPtrW(child, GWLP_WNDPROC, proc as *const () as isize);
        if old != 0 {
            OLD_PROCS.with(|m| {
                m.borrow_mut().insert(child as isize, old);
            });
        }
    }

    unsafe fn control_color(&self, msg: u32, hdc: HDC, child: HWND) -> LRESULT {
        let id = GetDlgCtrlID(child) as usize;
        if msg == WM_CTLCOLORSTATIC {
            if SETTING_TEXT.with(|v| v.get()) == 0 && LAYOUT_BUSY.with(|v| v.get()) == 0 {
                self.paint_child_scene(hdc, child);
            }
            let fg = match id {
                DONE_LABEL
                | RUN_STATUS
                | CONNECTION_STATUS
                | PROGRAM_STATUS
                | RESOURCES_STATUS
                | startup::ST_STATUS => ACCENT_DEEP,
                HEADER | TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | SETTINGS_HELP_TITLE
                | REPORT_TITLE | WALLPAPER_TITLE | NAV_TITLE | BATTLE_TITLE | UPDATES_TITLE
                | PROGRAM_TITLE | RESOURCES_TITLE => INK,
                PATH_LABEL
                | PORT_LABEL
                | DEV_LABEL
                | APP_LABEL
                | ROLE_LABEL
                | WALLPAPER_LABEL
                | OPACITY_LABEL
                | PANEL_DESC
                | SETTINGS_HELP
                | SORTIE_TARGET_CAPTION
                | startup::ST_CLIENT_LABEL
                | startup::ST_PROFILE_LABEL
                | startup::ST_TOUCH_LABEL
                | startup::ST_MUMU_LABEL
                | startup::ST_BRIDGE_LABEL => INK_2,
                _ => MUTED,
            };
            let fg = readable(fg, self.ui_transparency.get());
            SetTextColor(hdc, fg);
            SetBkMode(hdc, TRANSPARENT as i32);
            return GetStockObject(NULL_BRUSH) as LRESULT;
        }
        let (fg, bg, transparent) = if msg == WM_CTLCOLOREDIT {
            match id {
                PATH | PORT | SORTIE_CHAPTER | SORTIE_STAGE => (INK, INNER_BG, false),
                LOG | DETAIL_BODY | BATTLE_DETAIL | INFO_RESULTS => (INK_2, INNER_BG, false),
                WALLPAPER_PATH => (INK_2, INNER_BG, false),
                _ => (INK, INNER_BG, false),
            }
        } else if msg == WM_CTLCOLORLISTBOX {
            (INK, INNER_BG, false)
        } else {
            (INK, CARD, false)
        };
        SetTextColor(hdc, fg);
        SetBkColor(hdc, bg);
        SetBkMode(
            hdc,
            if transparent {
                TRANSPARENT as i32
            } else {
                OPAQUE as i32
            },
        );
        cached_brush(bg) as LRESULT
    }

    unsafe fn measure_own_item(&self, item: *mut MEASUREITEMSTRUCT) {
        if item.is_null() {
            return;
        }
        let item = &mut *item;
        if item.CtlType == ODT_LISTBOX_RAW && item.CtlID as usize == DEVICES {
            item.itemHeight = sp(DEVICE_ROW) as u32;
        } else if item.CtlType == ODT_COMBOBOX_RAW
            && (matches!(
                item.CtlID as usize,
                INSTANCE | APPLICATION | ROLE | DONE_LABEL | PORT | ADD_TASK
            ) || startup::STARTUP_COMBOS.contains(&(item.CtlID as usize)))
        {
            item.itemHeight = sp(32) as u32;
        }
    }

    unsafe fn paint_surface(&self, hdc: HDC) {
        set_ui_scale(self.scale.get());
        if SETTING_TEXT.with(|v| v.get()) > 0 {
            InvalidateRect(self.hwnd, ptr::null(), 0);
            return;
        }
        if !self.ensure_scene() {
            return;
        }
        let sc = self.scene.borrow();
        if let Some(c) = sc.as_ref() {
            let _ = BitBlt(hdc, 0, 0, c.cw, c.ch, c.dc, 0, 0, SRCCOPY);
        }
    }

    unsafe fn paint_child_scene(&self, hdc: HDC, child: HWND) {
        if child.is_null() || hdc.is_null() {
            return;
        }
        let mut rc = mem::zeroed::<RECT>();
        GetWindowRect(child, &mut rc);
        let mut origin = POINT {
            x: rc.left,
            y: rc.top,
        };
        let mut corner = POINT {
            x: rc.right,
            y: rc.bottom,
        };
        MapWindowPoints(ptr::null_mut(), self.hwnd, &mut origin, 1);
        MapWindowPoints(ptr::null_mut(), self.hwnd, &mut corner, 1);
        let w = corner.x - origin.x;
        let h = corner.y - origin.y;
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.ensure_scene() {
            return;
        }
        let sc = self.scene.borrow();
        if let Some(c) = sc.as_ref() {
            let _ = BitBlt(hdc, 0, 0, w, h, c.dc, origin.x, origin.y, SRCCOPY);
        }
    }

    unsafe fn ensure_scene(&self) -> bool {
        if LAYOUT_BUSY.with(|v| v.get()) > 0 {
            InvalidateRect(self.hwnd, ptr::null(), 0);
            return false;
        }
        let s = self.scale.get();
        let mut rc = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rc);
        let cw = rc.right.max(1);
        let ch = rc.bottom.max(1);
        let checked = self.daily.selected().count() as u8;
        let key = (
            match self.tab.get() {
                PAGE_DAILY if self.focus_task.get() == 0 => {
                    500 + self.startup.borrow().paint_key() as usize
                }
                PAGE_DAILY => 0,
                PAGE_BATTLE => 1,
                PAGE_TOOLS => self.info.tab.get(),
                _ => self.settings_section.get(),
            },
            self.focus_task.get() as u8,
            self.sortie_mode.get() as u8,
            self.sortie_difficulty.get() as u8,
            (self.pending.borrow().is_some() || self.shutdown.active()) as u8,
            checked,
            self.wallpaper_version.get(),
            self.port_focused(),
            check_state(AUTO_DETECT),
            self.ui_transparency.get(),
        );
        {
            let sc = self.scene.borrow();
            if let Some(c) = sc.as_ref() {
                if c.cw == cw && c.ch == ch && (c.scale - s).abs() < 0.001 && c.key == key {
                    return true;
                }
            }
        }
        let mut sc = self.scene.borrow_mut();
        let need_new = !matches!(sc.as_ref(), Some(c) if c.cw == cw && c.ch == ch);
        if need_new {
            let screen = GetDC(self.hwnd);
            unsafe fn dib(screen: HDC, w: i32, h: i32) -> (HDC, HBITMAP) {
                let dc = CreateCompatibleDC(screen);
                let mut bmi: BITMAPINFO = mem::zeroed();
                bmi.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut std::ffi::c_void = ptr::null_mut();
                let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
                (dc, bmp)
            }
            let (dc, bmp) = dib(screen, cw, ch);
            let (base_dc, base_bmp) = dib(screen, cw, ch);
            ReleaseDC(self.hwnd, screen);
            if dc.is_null() || bmp.is_null() || base_dc.is_null() || base_bmp.is_null() {
                for (d, b) in [(dc, bmp), (base_dc, base_bmp)] {
                    if !d.is_null() {
                        DeleteDC(d);
                    }
                    if !b.is_null() {
                        DeleteObject(b);
                    }
                }
                return false;
            }
            if let Some(old) = sc.take() {
                DeleteObject(old.bmp);
                DeleteDC(old.dc);
                DeleteObject(old.base_bmp);
                DeleteDC(old.base_dc);
            }
            let _ = SelectObject(dc, bmp);
            let _ = SelectObject(base_dc, base_bmp);
            *sc = Some(SceneCache {
                dc,
                bmp,
                cw,
                ch,
                scale: s,
                key,
                base_dc,
                base_bmp,
                base_key: (u32::MAX, 255),
            });
        }
        let Some(c) = sc.as_mut() else {
            return false;
        };
        c.key = key;
        c.scale = s;
        set_ui_scale(s);
        let w = ((cw as f32 / s).round() as i32).max(1040);
        let h = ((ch as f32 / s).round() as i32).max(640);
        let base_key = (self.wallpaper_version.get(), self.ui_transparency.get());
        if c.base_key != base_key {
            c.base_key = base_key;
            self.paint_base(c.base_dc, w, h);
        }
        let _ = BitBlt(c.dc, 0, 0, c.cw, c.ch, c.base_dc, 0, 0, SRCCOPY);
        self.paint_scene(c.dc, w, h);
        true
    }

    unsafe fn paint_base(&self, hdc: HDC, w: i32, h: i32) {
        // Soft vertical wash. Painted as a handful of wide bands so it stays
        // cheap in the cached scene bitmap and leans on no extra GDI+ bindings.
        let bands = 64;
        for i in 0..bands {
            let t0 = i as f32 / bands as f32;
            let t1 = (i + 1) as f32 / bands as f32;
            let top = (h as f32 * t0).floor() as i32;
            let bottom = (h as f32 * t1).ceil() as i32 + 1;
            fill_rect_r(
                hdc,
                RECT {
                    left: 0,
                    top,
                    right: w,
                    bottom: bottom.min(h),
                },
                lerp_rgb(BG_TOP, BG_BOTTOM, t0),
            );
        }
        let wall = self.wallpaper.borrow();
        let glass = self.glass();
        let gp = gfx(hdc);
        if !gp.is_null() {
            if let Some(bitmap) = wall.as_ref() {
                let scene_w = w as f32;
                let scene_h = h as f32;
                let iw = bitmap.width.max(1) as f32;
                let ih = bitmap.height.max(1) as f32;
                let cover = (scene_w / iw).max(scene_h / ih);
                let dw = iw * cover;
                let dh = ih * cover;
                let dx = (scene_w - dw) / 2.0;
                let dy = (scene_h - dh) / 2.0;
                let _ = GdipDrawImageRect(gp, bitmap.bitmap, dx, dy, dw, dh);
                gp_round_rect(
                    gp,
                    RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                    0.0,
                    Some((BG, glass.veil)),
                    None,
                );
            } else {
                // Two cool ambient glows anchor the composition without
                // competing with text or card content.
                gp_glow(
                    gp,
                    w as f32 * 0.86,
                    30.0,
                    w as f32 * 0.42,
                    260.0,
                    GLOW_A,
                    44,
                );
                gp_glow(
                    gp,
                    w as f32 * 0.04,
                    h as f32 * 0.42,
                    w as f32 * 0.34,
                    320.0,
                    GLOW_B,
                    30,
                );
                gp_glow(
                    gp,
                    w as f32 * 0.62,
                    h as f32 * 0.98,
                    w as f32 * 0.30,
                    220.0,
                    GLOW_A,
                    20,
                );
            }
            gp_round_rect(
                gp,
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: 50,
                },
                0.0,
                Some((CARD, glass.bar)),
                None,
            );
            gp_line(gp, 0.0, 50.0, w as f32, 50.0, HAIRLINE, 255, 1.0);
            gp_round_rect(
                gp,
                RECT {
                    left: 0,
                    top: h - 58,
                    right: w,
                    bottom: h,
                },
                0.0,
                Some((CARD, glass.bar)),
                None,
            );
            gp_line(
                gp,
                0.0,
                (h - 58) as f32,
                w as f32,
                (h - 58) as f32,
                HAIRLINE,
                255,
                1.0,
            );
            GdipDeleteGraphics(gp);
        }
    }

    unsafe fn paint_scene(&self, hdc: HDC, w: i32, h: i32) {
        let geo = Geometry::new(w, h);
        match self.tab.get() {
            PAGE_DAILY => {
                self.paint_log_card(hdc, &geo);
                self.paint_daily_cards(hdc, &geo);
            }
            PAGE_BATTLE => {
                self.paint_battle_cards(hdc, &geo);
            }
            PAGE_TOOLS => {
                self.paint_tools_card(hdc, geo.tools_card());
            }
            _ => {
                self.paint_settings_cards(hdc, &geo);
            }
        }
    }

    unsafe fn paint_log_card(&self, hdc: HDC, g: &Geometry) {
        let busy = self.pending.borrow().is_some() || self.shutdown.active();
        let chip = RECT {
            left: g.right.right() - 174,
            top: g.report_title_y + 2,
            right: g.right.right() - 110,
            bottom: g.report_title_y + 26,
        };
        let glass = self.glass();
        let gp = gfx(hdc);
        if !gp.is_null() {
            gp_card(gp, rect_of(g.right), glass);
            gp_round_rect(
                gp,
                rect_of(g.log_box),
                12.0,
                Some((INNER_BG, glass.card.max(235))),
                Some((HAIRLINE, 255, 1.0)),
            );
            let chip_bg = if busy { WARN_SOFT } else { ACCENT_SOFT };
            gp_round_rect(gp, chip, 12.0, Some((chip_bg, 255)), None);
            let dot = if busy { WARN_DOT } else { ACCENT };
            gp_ellipse(
                gp,
                RECT {
                    left: chip.left + 10,
                    top: chip.top + 8,
                    right: chip.left + 18,
                    bottom: chip.top + 16,
                },
                Some((dot, 255)),
                None,
            );
            GdipDeleteGraphics(gp);
        }
        let (fg, label) = if busy {
            (WARN, "运行中")
        } else {
            (ACCENT_DARK, "就绪")
        };
        draw_text(
            hdc,
            label,
            RECT {
                left: chip.left + 22,
                top: chip.top,
                right: chip.right,
                bottom: chip.bottom,
            },
            fg,
            self.fonts().small_bold,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe fn port_focused(&self) -> bool {
        let combo = self.control(PORT);
        let focus = GetFocus();
        !combo.is_null() && (focus == combo || IsChild(combo, focus) != 0)
    }

    unsafe fn paint_port(&self, hdc: HDC, field: B4) {
        let gp = gfx(hdc);
        if !gp.is_null() {
            let border = if self.port_focused() {
                (ACCENT, 255, 1.6)
            } else {
                (HAIRLINE, 255, 1.0)
            };
            gp_round_rect(
                gp,
                rect_of(field),
                10.0,
                Some((INNER_BG, 255)),
                Some(border),
            );
            GdipDeleteGraphics(gp);
        }
        draw_text(
            hdc,
            PORT_PREFIX,
            rect_of(field.inset(FIELD_PAD, 0)),
            INK_2,
            self.fonts().regular,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe fn paint_daily_cards(&self, hdc: HDC, g: &Geometry) {
        let focus = self.focus_task.get();
        let (_, content) = self.task_panel(g);
        let supported = focus < COUNT;
        let chip = RECT {
            left: g.middle.right() - 22 - 64,
            top: g.panel_title_y + 2,
            right: g.middle.right() - 22,
            bottom: g.panel_title_y + 26,
        };
        let glass = self.glass();
        let gp = gfx(hdc);
        if !gp.is_null() {
            // Each column reads as its own surface, with the ambient gradient
            // breathing through the 16px gutters between them.
            gp_card(gp, rect_of(g.left), glass);
            gp_card(gp, rect_of(g.middle), glass);
            let divider = |y: i32| {
                gp_line(
                    gp,
                    (g.left.x + 16) as f32,
                    y as f32,
                    (g.left.right() - 16) as f32,
                    y as f32,
                    HAIRLINE,
                    255,
                    1.0,
                );
            };
            divider(g.tasks_title_y + 36);
            divider(g.all.y - 13);
            divider(g.done_box.y - 12);
            if focus != NO_TASK {
                let chip_bg = if supported { ACCENT_SOFT } else { PILL_BG };
                gp_round_rect(gp, chip, 12.0, Some((chip_bg, 255)), None);
            }
            if focus == 0 {
                gp_round_rect(
                    gp,
                    rect_of(content),
                    12.0,
                    Some((INNER_BG, 255)),
                    Some((HAIRLINE, 255, 1.0)),
                );
            } else if focus != NO_TASK {
                gp_round_rect(
                    gp,
                    rect_of(content),
                    12.0,
                    Some((INNER_BG, 255)),
                    Some((HAIRLINE, 255, 1.0)),
                );
            }
            if let Some(slot) = self.daily.drop_slot() {
                let scroll = if self.daily.overflow() > 0 { 18 } else { 0 };
                let y = g.rows_y + slot as i32 * g.row_step - 3;
                gp_line(
                    gp,
                    (g.left.x + 10) as f32,
                    y as f32,
                    (g.left.right() - 46 - scroll) as f32,
                    y as f32,
                    ACCENT_DEEP,
                    255,
                    2.0,
                );
            }
            GdipDeleteGraphics(gp);
        }
        let checked = self.daily.selected().count();
        draw_text(
            hdc,
            &format!("已选 {checked}"),
            RECT {
                left: g.left.x + 95,
                top: g.tasks_title_y,
                right: g.left.right() - 16,
                bottom: g.tasks_title_y + 26,
            },
            MUTED,
            self.fonts().small_bold,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            "完成后",
            rect_of(g.done_box),
            MUTED,
            self.fonts().label_bold,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if focus == NO_TASK {
            return;
        }
        let (fg, label) = if supported {
            (ACCENT_DARK, "已接入")
        } else {
            (MUTED, "仅设置")
        };
        draw_text(
            hdc,
            label,
            chip,
            fg,
            self.fonts().small_bold,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if focus == 0 {
            self.paint_startup_panel(hdc, content);
        }
    }

    unsafe fn paint_settings_cards(&self, hdc: HDC, g: &Geometry) {
        let section = self.settings_section.get();
        let mut card = g.set_card;
        let mut rail = g.left;
        rail.h = 54 + SETTINGS_NAV.len() as i32 * 72 + 6;
        // Leave the real wallpaper visible below its controls.
        if section == NAV_WALLPAPER {
            card.h = 236;
        }
        let glass = self.glass();
        let gp = gfx(hdc);
        if !gp.is_null() {
            gp_card(gp, rect_of(rail), glass);
            gp_card(gp, rect_of(card), glass);
            if section == NAV_UPDATES {
                gp_line(
                    gp,
                    (card.x + 24) as f32,
                    (card.y + 234) as f32,
                    (card.right() - 24) as f32,
                    (card.y + 234) as f32,
                    BORDER,
                    255,
                    1.0,
                );
            }
            let fields: &[B4] = match section {
                NAV_WALLPAPER => &[g.set_wall_box],
                NAV_HELP | NAV_UPDATES => &[],
                _ => &[g.set_path_box, g.set_devices],
            };
            for &field in fields {
                gp_round_rect(
                    gp,
                    rect_of(field),
                    10.0,
                    Some((INNER_BG, 255)),
                    Some((HAIRLINE, 255, 1.0)),
                );
            }
            GdipDeleteGraphics(gp);
        }
        let hint = match section {
            NAV_WALLPAPER => {
                "选择本地图片后立即预览。恢复默认只清除壁纸设置，保留原图。下方调整界面透明度。"
            }
            NAV_UPDATES => {
                "检查 GitHub 发布的程序与资源版本，或选择本地更新包。检查时不会自动安装。"
            }
            NAV_HELP => "从连接模拟器到运行任务",
            _ if check_state(AUTO_DETECT) => {
                "选择运行中的 MuMu，再选择 XXL 应用。大号和小号由你标记。"
            }
            _ => "请手动选择 adb.exe，刷新已连接的设备，或填写本机端口并连接。",
        };
        draw_text(
            hdc,
            hint,
            RECT {
                left: card.x + 24,
                top: card.y + 46,
                right: card.right() - 24,
                bottom: card.y + 68,
            },
            MUTED,
            self.fonts().small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if section == NAV_CONNECTION {
            self.paint_port(hdc, g.set_port_box);
        }
    }

    unsafe fn paint_battle_cards(&self, hdc: HDC, g: &Geometry) {
        let glass = self.glass();
        let gp = gfx(hdc);
        if !gp.is_null() {
            gp_card(gp, rect_of(g.set_card), glass);
            gp_round_rect(
                gp,
                rect_of(Self::battle_box(g)),
                12.0,
                Some((INNER_BG, 255)),
                Some((HAIRLINE, 255, 1.0)),
            );
            GdipDeleteGraphics(gp);
        }
    }

    unsafe fn paint_tools_card(&self, hdc: HDC, card: B4) {
        let gp = gfx(hdc);
        if !gp.is_null() {
            gp_card(gp, rect_of(card), self.glass());
            gp_round_rect(
                gp,
                rect_of(info_results_box(card)),
                10.0,
                Some((INNER_BG, 255)),
                Some((HAIRLINE, 255, 1.0)),
            );
            GdipDeleteGraphics(gp);
        }
    }

    unsafe fn draw_settings_nav(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let r = ds.rcItem;
        let active = self.settings_section.get() == id;
        let pressed = ds.itemState & ODS_SELECTED_RAW != 0;
        let hovered = hover_id() == id;
        let focused = ds.hwndItem == GetFocus();
        let gp = gfx(ds.hDC);
        let pill = RECT {
            left: r.left + 4,
            top: r.top + 4,
            right: r.right - 4,
            bottom: r.bottom - 4,
        };
        if !gp.is_null() {
            if active {
                gp_round_rect(
                    gp,
                    pill,
                    11.0,
                    Some((ACCENT_SOFT, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
                gp_round_rect(
                    gp,
                    RECT {
                        left: r.left + 8,
                        right: r.left + 11,
                        top: r.top + 16,
                        bottom: r.bottom - 16,
                    },
                    1.5,
                    Some((ACCENT, 255)),
                    None,
                );
            } else if pressed {
                gp_round_rect(gp, pill, 11.0, Some((ACCENT_SOFT, 255)), None);
            } else if hovered {
                gp_round_rect(gp, pill, 11.0, Some((INNER_BG, 255)), None);
            }
            if focused {
                gp_round_rect(
                    gp,
                    RECT {
                        left: pill.left + 1,
                        top: pill.top + 1,
                        right: pill.right - 1,
                        bottom: pill.bottom - 1,
                    },
                    10.0,
                    None,
                    Some((ACCENT, 180, 1.5)),
                );
            }
            let kind = match id {
                NAV_WALLPAPER => 5,
                NAV_UPDATES => 6,
                NAV_HELP => 7,
                _ => 4,
            };
            let color = if active {
                ACCENT
            } else if hovered {
                INK
            } else {
                INK_2
            };
            gp_icon(
                gp,
                kind,
                r.left + 24,
                (r.top + r.bottom) / 2 - 8,
                16,
                color,
                1.6,
            );
            GdipDeleteGraphics(gp);
        }
        let detail = match id {
            NAV_WALLPAPER => "壁纸与界面透明度",
            NAV_UPDATES => "程序版本与图像模板",
            NAV_HELP => "首次使用与执行顺序",
            _ => "ADB 路径、端口与设备",
        };
        let label = RECT {
            left: r.left + 48,
            right: r.right - 8,
            top: r.top + 9,
            bottom: r.top + 33,
        };
        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
        draw_text(
            ds.hDC,
            &self.text(id),
            label,
            if active { ACCENT_DEEP } else { INK },
            self.fonts().semibold,
            flags,
        );
        draw_text(
            ds.hDC,
            detail,
            RECT {
                top: r.top + 34,
                bottom: r.bottom - 8,
                ..label
            },
            MUTED,
            self.fonts().small,
            flags,
        );
    }

    unsafe fn draw_own_item(&self, item: *const DRAWITEMSTRUCT) {
        if item.is_null() {
            return;
        }
        set_ui_scale(self.scale.get());
        let mut owned = ptr::read(item);
        owned.rcItem = rect_logical(owned.rcItem);
        let ds = &owned;
        if ds.hDC.is_null() {
            return;
        }
        if SETTING_TEXT.with(|v| v.get()) > 0 {
            InvalidateRect(ds.hwndItem, ptr::null(), 0);
            return;
        }
        if LAYOUT_BUSY.with(|v| v.get()) > 0 {
            InvalidateRect(ds.hwndItem, ptr::null(), 0);
            return;
        }
        let id = ds.CtlID as usize;
        // List items share a DC. Restoring the entire control here would
        // erase every row drawn before the last WM_DRAWITEM.
        if matches!(
            id,
            DEVICES | PORT | INSTANCE | APPLICATION | ROLE | DONE_LABEL | ADD_TASK
        ) || startup::STARTUP_COMBOS.contains(&id)
        {
            FillRect(ds.hDC, &(*item).rcItem, cached_brush(INNER_BG) as HBRUSH);
            if ds.itemID == u32::MAX {
                return;
            }
            if id == INSTANCE {
                self.draw_instance(ds);
                return;
            }
            if matches!(id, PORT | ADD_TASK | APPLICATION | ROLE | DONE_LABEL)
                || startup::STARTUP_COMBOS.contains(&id)
            {
                self.draw_combo_option(ds);
                return;
            }
        } else {
            self.paint_child_scene(ds.hDC, ds.hwndItem);
        }
        if id == DEVICES {
            self.draw_list_item(ds);
        } else if INFO_TABS.contains(&id) {
            self.draw_info_tab(ds, id);
        } else if TABS.contains(&id)
            || matches!(id, UPDATE_GENERAL | UPDATE_ADV)
            || id == startup::ST_TAB_GENERAL
            || id == startup::ST_TAB_ADVANCED
        {
            self.draw_tab_item(ds, id);
        } else if SETTINGS_NAV.contains(&id) {
            self.draw_settings_nav(ds, id);
        } else if task_index(id).is_some() {
            self.draw_check_item(ds, id);
        } else if removed_index(id).is_some() {
            let enabled = ds.itemState & ODS_DISABLED_RAW == 0;
            let color = if !enabled {
                DISABLED_TEXT
            } else if ds.itemState & ODS_SELECTED_RAW != 0 {
                ACCENT_DEEP
            } else {
                MUTED
            };
            let gp = gfx(ds.hDC);
            if !gp.is_null() {
                let x = (ds.rcItem.left + ds.rcItem.right) as f32 / 2.0;
                let y = (ds.rcItem.top + ds.rcItem.bottom) as f32 / 2.0;
                gp_line(gp, x - 4.0, y - 4.0, x + 4.0, y + 4.0, color, 210, 1.4);
                gp_line(gp, x - 4.0, y + 4.0, x + 4.0, y - 4.0, color, 210, 1.4);
                GdipDeleteGraphics(gp);
            }
        } else if id == AUTO_DETECT
            || MARKET_OPTION_IDS.contains(&id)
            || startup::STARTUP_CHECKS.contains(&id)
            || UPDATE_OPTIONS.contains(&id)
            || EXTRA_CHECKS.contains(&id)
            || id == INFO_CURRENT
        {
            self.draw_checkbox(ds, id);
        } else {
            self.draw_button_item(ds, id);
        }
        // Keep keyboard focus distinct from both the viewed row and its check mark.
        // Focus uses a soft accent ring instead of the old system-blue box.
        let focusable = !(id == DEVICES
            || id == CHECK_LOGIN
            || task_index(id).is_some()
            || removed_index(id).is_some());
        if focusable && ds.hwndItem == GetFocus() {
            let gp = gfx(ds.hDC);
            if !gp.is_null() {
                let r = ds.rcItem;
                let (inset, radius, color, width) = if TABS.contains(&id) {
                    (6, 11.0, ACCENT, 1.5)
                } else if id == LOGIN {
                    (3, 10.0, CARD, 1.8)
                } else if SETTINGS_NAV.contains(&id) {
                    (0, 0.0, ACCENT, 0.0)
                } else {
                    (2, 9.0, ACCENT, 1.5)
                };
                if width > 0.0 {
                    gp_round_rect(
                        gp,
                        RECT {
                            left: r.left + inset,
                            top: r.top + inset,
                            right: r.right - inset,
                            bottom: r.bottom - inset,
                        },
                        radius,
                        None,
                        Some((color, 200, width)),
                    );
                }
                GdipDeleteGraphics(gp);
            }
        }
    }

    unsafe fn draw_tab_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        if ds.itemID == u32::MAX {
            return;
        }
        let (selected, kind, iconed) = match id {
            TAB_DAILY => (self.tab.get() == PAGE_DAILY, 0, true),
            TAB_BATTLE => (self.tab.get() == PAGE_BATTLE, 1, true),
            TAB_TOOLS => (self.tab.get() == PAGE_TOOLS, 2, true),
            UPDATE_GENERAL => (!self.config.advanced.get(), 0, false),
            UPDATE_ADV => (self.config.advanced.get(), 0, false),
            startup::ST_TAB_GENERAL => (self.startup_panel_active(), 0, false),
            startup::ST_TAB_ADVANCED => (false, 0, false),
            _ => (self.tab.get() == PAGE_SETTINGS, 3, true),
        };
        let disabled = ds.itemState & ODS_DISABLED_RAW != 0;
        let pressed = !disabled && ds.itemState & ODS_SELECTED_RAW != 0;
        let hovered = !disabled && hover_id() == id;
        let label = self.text(id);
        let face = self.fonts().semibold;
        let tw = text_width(hdc, &label, face);
        let icon_w = if iconed { 16 } else { 0 };
        let gap = if iconed { 8 } else { 0 };
        let total = icon_w + gap + tw;
        let pill = RECT {
            left: rect.left + 5,
            top: rect.top + 3,
            right: rect.right - 5,
            bottom: rect.bottom - 5,
        };
        let color = if disabled {
            DISABLED_TEXT
        } else if selected {
            ACCENT
        } else if hovered {
            INK
        } else {
            INK_2
        };
        let gp = gfx(hdc);
        if !gp.is_null() {
            if selected && !disabled {
                gp_shadow(gp, pill, 11.0, 14);
                gp_round_rect(
                    gp,
                    pill,
                    11.0,
                    Some((ACCENT_SOFT, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
            } else if pressed {
                gp_round_rect(gp, pill, 11.0, Some((ACCENT_SOFT, 255)), None);
            } else if hovered {
                gp_round_rect(gp, pill, 11.0, Some((INNER_BG, 255)), None);
            }
            let sx = (rect.left + rect.right - total) / 2;
            let iy = (rect.top + rect.bottom) / 2 - 1 - icon_w / 2;
            if iconed && !disabled {
                gp_icon(gp, kind, sx, iy, icon_w, color, 1.7);
            }
            GdipDeleteGraphics(gp);
        }
        draw_text(
            hdc,
            &label,
            RECT {
                left: (rect.left + rect.right - total) / 2 + icon_w + gap,
                top: rect.top + 2,
                right: rect.right,
                bottom: rect.bottom - 4,
            },
            if disabled {
                DISABLED_TEXT
            } else if selected {
                ACCENT_DEEP
            } else {
                color
            },
            face,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe fn draw_button_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let enabled = (ds.itemState & ODS_DISABLED_RAW) == 0;
        let pressed = (ds.itemState & ODS_SELECTED_RAW) != 0;
        let label = self.text(id);
        let primary = matches!(id, LOGIN | UPDATE_RUN);
        let mode_selected = mode_from_control(id) == Some(self.sortie_mode.get());
        let diff_selected = diff_from_control(id) == Some(self.sortie_difficulty.get());
        let opacity_selected = opacity_from_control(id) == Some(self.ui_transparency.get());
        let soft = matches!(
            id,
            CONNECT
                | SORTIE_ACTION
                | QUICK_PET
                | QUICK_STORY
                | PROGRAM_CHECK
                | RESOURCES_CHECK
                | PROGRAM_APPLY
                | RESOURCES_APPLY
        ) || mode_selected
            || diff_selected
            || opacity_selected;
        let ghost = matches!(id, CLEAR);
        let hovered = hover_id() == id;
        let (bg, border, fg): (u32, Option<(u32, u8, f32)>, u32) =
            if primary && self.shutdown.active() {
                (if pressed { INK } else { WARN }, None, CARD)
            } else if primary && !enabled {
                (rgb(226, 231, 244), None, rgb(140, 152, 176))
            } else if !enabled {
                (
                    rgb(241, 244, 249),
                    Some((HAIRLINE, 255, 1.0)),
                    DISABLED_TEXT,
                )
            } else if primary {
                (
                    if pressed {
                        ACCENT_PRESSED
                    } else if hovered {
                        ACCENT_HOVER
                    } else {
                        ACCENT
                    },
                    None,
                    CARD,
                )
            } else if ghost {
                (
                    if pressed {
                        ACCENT_SOFT
                    } else if hovered {
                        INNER_BG
                    } else {
                        CARD
                    },
                    None,
                    if hovered || pressed { INK } else { INK_2 },
                )
            } else if soft {
                (
                    if pressed {
                        ACCENT_LINE
                    } else if hovered {
                        rgb(221, 226, 250)
                    } else {
                        ACCENT_SOFT
                    },
                    Some((ACCENT_LINE, 255, 1.0)),
                    ACCENT_DEEP,
                )
            } else {
                (
                    if pressed {
                        ACCENT_SOFT
                    } else if hovered {
                        INNER_BG
                    } else {
                        CARD
                    },
                    Some((if hovered { PORT_BORDER } else { HAIRLINE }, 255, 1.0)),
                    INK_2,
                )
            };
        let cy = (rect.top + rect.bottom) / 2;
        let face = if primary {
            self.fonts().semibold
        } else {
            self.fonts().label_bold
        };
        let mut text_rect = RECT {
            left: rect.left + 4,
            top: rect.top,
            right: rect.right - 4,
            bottom: rect.bottom,
        };
        let mut flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
        let mut icon_x = 0;
        let with_icon = (primary && !self.shutdown.active()) || ghost;
        if with_icon {
            let tw = text_width(hdc, &label, face);
            let icon_w = if primary { 8 } else { 12 };
            let gap = if primary { 8 } else { 6 };
            let total = icon_w + gap + tw;
            icon_x = rect.left + (((rect.right - rect.left) - total) / 2).max(6);
            text_rect = RECT {
                left: icon_x + icon_w + gap,
                top: rect.top,
                right: rect.right - 2,
                bottom: rect.bottom,
            };
            flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
        }
        let gp = gfx(hdc);
        if !gp.is_null() {
            let radius = if primary { 12.0 } else { 10.0 };
            if primary {
                gp_shadow(gp, rect, radius, if pressed { 10 } else { 30 });
            }
            gp_round_rect(gp, rect, radius, Some((bg, 255)), border);
            // Icons sit above the surface fill so they are never occluded.
            if with_icon {
                if primary {
                    gp_polygon(
                        gp,
                        &[
                            (icon_x as f32, (cy - 5) as f32),
                            (icon_x as f32, (cy + 5) as f32),
                            ((icon_x + 8) as f32, cy as f32),
                        ],
                        fg,
                        255,
                    );
                } else {
                    gp_trash(gp, icon_x, cy - 7, fg);
                }
            }
            GdipDeleteGraphics(gp);
        }
        draw_text(hdc, &label, text_rect, fg, face, flags);
    }

    unsafe fn draw_check_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let enabled = (ds.itemState & ODS_DISABLED_RAW) == 0;
        let supported = task_index(id).is_some();
        let checked = supported && check_state(id);
        let focused = task_index(id) == Some(self.focus_task.get());
        let pressing = task_index(id).is_some_and(|i| self.daily.pressing(i));
        let dragging = task_index(id).is_some_and(|i| self.daily.moving(i));
        let full = self.text(id);
        let (base, badge) = full.split_once(" · ").unwrap_or((full.as_str(), ""));
        let text_right = rect.right - if supported { 6 } else { 52 };
        let fg = if !enabled {
            MUTED
        } else if focused || pressing || dragging {
            INK
        } else {
            INK_2
        };
        let cy = (rect.top + rect.bottom) / 2;
        let hovered = hover_id() == id;
        let keyboard = ds.hwndItem == GetFocus();
        let gp = gfx(hdc);
        if !gp.is_null() {
            let row = RECT {
                left: rect.left + 2,
                top: rect.top + 2,
                right: rect.right - 2,
                bottom: rect.bottom - 2,
            };
            if pressing {
                // Held state: a stronger fill and border than the normal selected row.
                gp_shadow(gp, row, 10.0, 18);
                gp_round_rect(
                    gp,
                    row,
                    10.0,
                    Some((ACCENT_LINE, 255)),
                    Some((ACCENT, 255, 1.8)),
                );
                gp_round_rect(
                    gp,
                    RECT {
                        left: row.left + 1,
                        right: row.left + 5,
                        top: row.top + 8,
                        bottom: row.bottom - 8,
                    },
                    1.8,
                    Some((ACCENT, 255)),
                    None,
                );
            } else if focused {
                gp_shadow(gp, row, 10.0, 12);
                gp_round_rect(
                    gp,
                    row,
                    10.0,
                    Some((ACCENT_SOFT, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
                gp_round_rect(
                    gp,
                    RECT {
                        left: row.left + 1,
                        right: row.left + 4,
                        top: row.top + 9,
                        bottom: row.bottom - 9,
                    },
                    1.5,
                    Some((ACCENT, 255)),
                    None,
                );
            } else if hovered && enabled {
                gp_round_rect(gp, row, 10.0, Some((INNER_BG, 255)), None);
            }
            let sx = rect.left + 14;
            let sy = cy - 9;
            let cb = RECT {
                left: sx,
                top: sy,
                right: sx + 18,
                bottom: sy + 18,
            };
            if checked {
                gp_round_rect(gp, cb, 5.0, Some((ACCENT, 255)), None);
                gp_check(gp, (sx + 4) as f32, (sy + 4) as f32, 9.5, CARD, 1.9);
            } else {
                let edge = if focused {
                    ACCENT
                } else if hovered && enabled {
                    INK_2
                } else {
                    rgb(176, 187, 203)
                };
                gp_round_rect(gp, cb, 5.0, Some((CARD, 255)), Some((edge, 255, 1.4)));
            }
            if keyboard {
                gp_round_rect(gp, row, 10.0, None, Some((ACCENT, 190, 1.5)));
            }
            GdipDeleteGraphics(gp);
        }
        let face = if focused || pressing || dragging {
            self.fonts().semibold
        } else {
            self.fonts().regular
        };
        draw_text(
            hdc,
            base,
            RECT {
                left: rect.left + 44,
                top: rect.top,
                right: text_right.max(rect.left + 48),
                bottom: rect.bottom,
            },
            fg,
            face,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        if !supported {
            let tw = text_width(hdc, badge, self.fonts().small);
            let sw = (tw + 16).clamp(40, 56);
            let bx = rect.right - 10 - sw;
            let pill = RECT {
                left: bx,
                top: cy - 10,
                right: bx + sw,
                bottom: cy + 10,
            };
            let gp = gfx(hdc);
            if !gp.is_null() {
                gp_round_rect(gp, pill, 10.0, Some((PILL_BG, 255)), None);
                GdipDeleteGraphics(gp);
            }
            draw_text(
                hdc,
                badge,
                pill,
                MUTED,
                self.fonts().small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    unsafe fn draw_checkbox(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let enabled = (ds.itemState & ODS_DISABLED_RAW) == 0;
        let checked = check_state(id);
        let label = self.text(id);
        let fg = if !enabled {
            MUTED
        } else if checked {
            INK
        } else {
            INK_2
        };
        let cy = (rect.top + rect.bottom) / 2;
        let hovered = hover_id() == id;
        let gp = gfx(hdc);
        if !gp.is_null() {
            let sx = rect.left + 4;
            let sy = cy - 9;
            let cb = RECT {
                left: sx,
                top: sy,
                right: sx + 18,
                bottom: sy + 18,
            };
            if checked {
                gp_round_rect(gp, cb, 5.0, Some((ACCENT, 255)), None);
                gp_check(gp, (sx + 4) as f32, (sy + 4) as f32, 9.5, CARD, 1.9);
            } else {
                gp_round_rect(
                    gp,
                    cb,
                    5.0,
                    Some((CARD, 255)),
                    Some((
                        if hovered && enabled {
                            INK_2
                        } else {
                            rgb(176, 187, 203)
                        },
                        255,
                        1.4,
                    )),
                );
            }
            GdipDeleteGraphics(gp);
        }
        let face = if checked {
            self.fonts().semibold
        } else {
            self.fonts().medium
        };
        draw_text(
            hdc,
            &label,
            RECT {
                left: rect.left + 30,
                top: rect.top,
                right: rect.right - 4,
                bottom: rect.bottom,
            },
            fg,
            face,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn draw_combo_option(&self, ds: &DRAWITEMSTRUCT) {
        let selected = ds.itemState & ODS_SELECTED_RAW != 0;
        let placeholder = ds.hwndItem == self.control(ADD_TASK) && ds.itemID == 0;
        let mut r = ds.rcItem;
        if selected {
            let gp = gfx(ds.hDC);
            if !gp.is_null() {
                let mut mark = r;
                InflateRect(&mut mark, -5, -2);
                gp_round_rect(
                    gp,
                    mark,
                    7.0,
                    Some((ACCENT_SOFT, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
                if !placeholder {
                    gp_check(
                        gp,
                        (r.right - 23) as f32,
                        ((r.top + r.bottom) / 2 - 6) as f32,
                        12.0,
                        ACCENT,
                        1.8,
                    );
                }
                GdipDeleteGraphics(gp);
            }
        }
        r.left += 12;
        r.right -= if selected { 30 } else { 4 };
        draw_text(
            ds.hDC,
            &list_item_text(ds),
            r,
            if selected && !placeholder {
                ACCENT_DEEP
            } else {
                INK
            },
            if selected {
                self.fonts().medium
            } else {
                self.fonts().regular
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn draw_list_item(&self, ds: &DRAWITEMSTRUCT) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let selected = (ds.itemState & ODS_SELECTED_RAW) != 0;
        let text = list_item_text(ds);
        let (serial, state, model) = text
            .split_once("   [")
            .and_then(|(serial, rest)| {
                rest.split_once("]   ")
                    .map(|(state, model)| (serial, state, model))
            })
            .unwrap_or((text.as_str(), "", ""));
        let cy = (rect.top + rect.bottom) / 2;
        let gp = gfx(hdc);
        if !gp.is_null() {
            if selected {
                let card = RECT {
                    left: rect.left + 4,
                    top: rect.top + 3,
                    right: rect.right - 6,
                    bottom: rect.bottom - 3,
                };
                gp_shadow(gp, card, 10.0, 16);
                gp_round_rect(
                    gp,
                    card,
                    10.0,
                    Some((CARD, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
                gp_round_rect(
                    gp,
                    RECT {
                        left: card.left + 1,
                        right: card.left + 4,
                        top: card.top + 10,
                        bottom: card.bottom - 10,
                    },
                    1.5,
                    Some((ACCENT, 255)),
                    None,
                );
            }
            let dot = if state == "device" { ACCENT } else { WARN_DOT };
            if state == "device" {
                gp_ellipse(
                    gp,
                    RECT {
                        left: rect.left + 14,
                        top: cy - 7,
                        right: rect.left + 28,
                        bottom: cy + 7,
                    },
                    Some((ACCENT_SOFT, 255)),
                    None,
                );
            }
            gp_ellipse(
                gp,
                RECT {
                    left: rect.left + 17,
                    top: cy - 4,
                    right: rect.left + 25,
                    bottom: cy + 4,
                },
                Some((dot, 255)),
                None,
            );
            GdipDeleteGraphics(gp);
        }
        let mut serial_right = rect.right - 10;
        if !state.is_empty() {
            let sw = (text_width(hdc, state, self.fonts().small_bold) + 16).clamp(44, 120);
            let bx = rect.right - 10 - sw;
            let pill = RECT {
                left: bx,
                top: rect.top + 10,
                right: bx + sw,
                bottom: rect.top + 30,
            };
            let (sb, sf) = if state == "device" && selected {
                (ACCENT, CARD)
            } else if state == "device" {
                (ACCENT_SOFT, ACCENT_DARK)
            } else {
                (WARN_SOFT, WARN)
            };
            let gp = gfx(hdc);
            if !gp.is_null() {
                gp_round_rect(gp, pill, 10.0, Some((sb, 255)), None);
                GdipDeleteGraphics(gp);
            }
            draw_text(
                hdc,
                state,
                pill,
                sf,
                self.fonts().small_bold,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            serial_right = bx - 6;
        }
        draw_text(
            hdc,
            serial,
            RECT {
                left: rect.left + 36,
                top: rect.top + 5,
                right: serial_right.max(rect.left + 46),
                bottom: rect.top + 23,
            },
            INK,
            self.fonts().semibold,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_text(
            hdc,
            model,
            RECT {
                left: rect.left + 36,
                top: rect.top + 21,
                right: rect.right - 12,
                bottom: rect.bottom - 3,
            },
            MUTED,
            self.fonts().small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn set(&self, id: usize, text: &str) {
        let editable = matches!(
            id,
            PATH | PORT | WALLPAPER_PATH | SORTIE_CHAPTER | SORTIE_STAGE | UPDATE_NAME | NAMES
        );
        if !editable {
            let mut cache = self.texts.borrow_mut();
            if cache.get(id).and_then(|v| v.as_deref()) == Some(text) {
                return;
            }
            if cache.len() <= id {
                cache.resize(id + 1, None);
            }
            cache[id] = Some(text.to_owned());
        }
        let hwnd = self.control(id);
        SETTING_TEXT.with(|v| v.set(v.get() + 1));
        SetWindowTextW(hwnd, wide(text).as_ptr());
        SETTING_TEXT.with(|v| v.set(v.get().saturating_sub(1)));
        if !editable {
            // The real repaint happens after the command returns, with the
            // rebuilt scene already in place.
            InvalidateRect(hwnd, ptr::null(), 0);
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    unsafe fn text(&self, id: usize) -> String {
        let hwnd = self.control(id);
        let mut buf = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    unsafe fn choose(&self) -> Option<PathBuf> {
        self.choose_file(
            w!("ADB (adb.exe)\0adb.exe\0程序 (*.exe)\0*.exe\0"),
            w!("选择本机 adb.exe"),
        )
    }

    unsafe fn choose_wallpaper(&self) -> Option<PathBuf> {
        self.choose_file(
            w!("图片 (*.png;*.jpg;*.jpeg;*.bmp)\0*.png;*.jpg;*.jpeg;*.bmp\0所有文件 (*.*)\0*.*\0"),
            w!("选择界面壁纸"),
        )
    }

    unsafe fn choose_file(&self, filter: *const u16, title: *const u16) -> Option<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let mut buf = vec![0u16; 32768];
        let mut dialog = OPENFILENAMEW {
            lStructSize: mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: filter,
            lpstrTitle: title,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
            ..mem::zeroed()
        };
        if GetOpenFileNameW(&mut dialog) != 0 {
            let end = buf.iter().position(|&c| c == 0)?;
            return Some(std::ffi::OsString::from_wide(&buf[..end]).into());
        }
        None
    }

    unsafe fn init_wallpaper(&self) {
        let Some(file) = config_path("wallpaper.txt") else {
            return;
        };
        let text = match std::fs::read_to_string(file) {
            Ok(value) => value.trim().to_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => String::new(),
        };
        self.wallpaper_saved.set(true);
        self.set(WALLPAPER_PATH, &text);
        if let Some(wall) = load_wallpaper_bitmap(&text) {
            self.wallpaper.replace(Some(wall));
            self.wallpaper_version.set(1);
            self.set(WALLPAPER_LABEL, "当前使用已保存的图片");
        } else {
            self.set(WALLPAPER_LABEL, "界面壁纸 · 原图片不可用，当前显示默认背景");
            self.set(WALLPAPER_BROWSE, "重新选择");
            self.append_log("原图片不可用，已显示默认背景。请重新选择图片或恢复默认。");
        }
        self.enable_actions();
    }

    unsafe fn init_transparency(&self) {
        UI_TRANSPARENCY.store(self.ui_transparency.get(), Ordering::Relaxed);
        self.set(OPACITY_LABEL, &opacity_label(self.ui_transparency.get()));
    }

    unsafe fn set_ui_transparency(&self, level: u8) {
        if !OPACITY_LEVELS.contains(&level) {
            return;
        }
        let previous = self.ui_transparency.replace(level);
        UI_TRANSPARENCY.store(level, Ordering::Relaxed);
        let saved = save_ui_transparency(level).is_ok();
        if saved {
            self.set(OPACITY_LABEL, &opacity_label(level));
        } else {
            self.set(OPACITY_LABEL, "UI 透明度 · 未能保存，本次有效");
        }
        if !saved {
            self.append_log("UI 透明度本次有效，未能保存。请检查配置目录后重试。");
        } else if previous != level {
            self.append_log(&format!("已设置 UI 透明度：{}。", opacity_name(level)));
        }
        for id in OPACITY_BUTTONS {
            InvalidateRect(self.control(id), ptr::null(), 0);
        }
        let _ = RedrawWindow(
            self.hwnd,
            ptr::null(),
            ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }

    unsafe fn set_wallpaper(&self, path: Option<PathBuf>) {
        let text = path
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let new_wallpaper = if path.is_some() {
            let Some(wall) = load_wallpaper_bitmap(&text) else {
                self.set(WALLPAPER_LABEL, "无法读取所选图片，已保留原壁纸。");
                self.append_log("无法读取所选图片，已保留原壁纸。");
                return;
            };
            Some(wall)
        } else {
            None
        };
        let saved = save_wallpaper_config(&text).is_ok();
        if !saved && path.is_none() {
            self.set(WALLPAPER_LABEL, "界面壁纸 · 未能清除保存记录，请重试");
            self.append_log("未能清除壁纸记录，已保留当前背景。请重试“恢复默认”。");
            return;
        }
        if saved {
            self.wallpaper_saved.set(path.is_some());
        }
        if let Some(old) = self.wallpaper.replace(new_wallpaper) {
            GdipDisposeImage(old.bitmap);
        }
        self.wallpaper_version
            .set(self.wallpaper_version.get().wrapping_add(1));
        self.set(WALLPAPER_PATH, &text);
        self.set(WALLPAPER_BROWSE, "选择图片");
        self.set(
            WALLPAPER_LABEL,
            if !saved {
                "本次有效，未能保存。请检查配置目录后重新选择。"
            } else if path.is_some() {
                "已保存当前图片"
            } else {
                "已恢复默认背景"
            },
        );
        self.append_log(if !saved {
            "壁纸本次有效，未能保存。请检查配置目录后重新选择。"
        } else if path.is_some() {
            "已设置并保存界面壁纸。"
        } else {
            "已恢复默认背景。"
        });
        self.enable_actions();
        let _ = RedrawWindow(
            self.hwnd,
            ptr::null(),
            ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }

    unsafe fn dispose_graphics(&self) {
        if let Some(old) = self.wallpaper.borrow_mut().take() {
            if !old.bitmap.is_null() {
                GdipDisposeImage(old.bitmap);
            }
        }
        if let Some(sc) = self.scene.borrow_mut().take() {
            DeleteDC(sc.dc);
            DeleteObject(sc.bmp);
            DeleteDC(sc.base_dc);
            DeleteObject(sc.base_bmp);
        }
    }

    unsafe fn selected(&self) -> Option<Device> {
        let index = SendMessageW(self.control(DEVICES), LB_GETCURSEL, 0, 0);
        self.devices.borrow().get(index as usize).cloned()
    }

    unsafe fn update_status(&self, selected: Option<&Device>) {
        let status = if let Some(secs) = self.shutdown.remaining(Instant::now()) {
            format!("日常任务已完成，电脑将在 {secs} 秒后关机。请保存工作，点击左侧按钮可取消。")
        } else if self.info.is_running() {
            "正在读取用户信息，设备已锁定。可在工具页停止。".to_string()
        } else if let Some(run) = self.active.borrow().as_ref() {
            let total = run.tasks.len();
            let current = total - self.queue.borrow().len();
            let waiting = if current == total {
                "无".to_string()
            } else {
                run.tasks[current..].join(" → ")
            };
            format!(
                "{}    正在执行 {current}/{total}  {}    购买设置 {} 项    本轮已锁定\r\n待执行  {waiting}",
                self.target_label(&run.device), run.tasks[current - 1], run.purchases
            )
        } else if self.tab.get() == PAGE_BATTLE {
            let target = selected
                .filter(|d| d.state == "device")
                .map(|d| self.target_label(d))
                .unwrap_or_else(|| "请先选择就绪设备".into());
            let mode = self.sortie_mode.get();
            let order = if mode.available() {
                format!("单次出击：{}", mode.label())
            } else {
                format!("单次出击：{}（挑战尚未接入）", mode.label())
            };
            format!("{target}    {order}\r\n上方一键功能独立运行，下方为单次出击设置。运行记录见“日常”。")
        } else if self.tab.get() == PAGE_TOOLS {
            let target = selected
                .filter(|d| d.state == "device")
                .map(|d| self.target_label(d))
                .unwrap_or_else(|| "请先选择就绪设备".into());
            format!(
                "{target}    {}\r\n切换游戏内账号前请先清空记录。",
                self.text(self.info.tab.get())
            )
        } else {
            let names = self
                .daily
                .selected()
                .map(|i| self.row_name(i))
                .collect::<Vec<_>>();
            let target = selected
                .filter(|d| d.state == "device")
                .map(|d| self.target_label(d))
                .unwrap_or_else(|| "请先选择就绪设备".into());
            let count = if check_state(CHECK_MARKET) {
                purchase_labels(&market_options_from_state()).len()
            } else {
                0
            };
            let order = if check_state(CHECK_SORTIE) && !self.sortie_mode.get().available() {
                "挑战尚未接入，请更换出击模式或取消勾选出击".into()
            } else if !self.valid_updates() {
                "请检查更新数据的识别选项、指定伙伴和背包范围".into()
            } else if names.is_empty() {
                "请勾选要运行的任务".into()
            } else {
                names.join(" → ")
            };
            format!(
                "{target}    已选 {} 项    购买设置 {count} 项\r\n执行顺序  {order}",
                names.len()
            )
        };
        self.set(RUN_STATUS, &status);
    }

    unsafe fn set_enabled(&self, id: usize, enabled: bool) {
        let child = self.control(id);
        if child.is_null() {
            return;
        }
        let was_enabled = EnableWindow(child, enabled as i32) != 0;
        if was_enabled != enabled {
            InvalidateRect(child, ptr::null(), 0);
        }
    }

    unsafe fn enable_actions(&self) {
        let countdown = self.shutdown.active();
        let idle = self.pending.borrow().is_none() && !countdown && !self.updates.busy();
        self.enable_updates(idle);
        self.enable_daily_list(idle);
        self.set_enabled(DONE_LABEL, idle);
        for id in
            MARKET_OPTION_IDS
                .into_iter()
                .chain([CONNECT, PORT, PATH, BROWSE, DEVICES, AUTO_DETECT])
        {
            self.set_enabled(id, idle);
        }
        for id in startup::STARTUP_COMBOS {
            self.set_enabled(id, idle);
        }
        for id in startup::STARTUP_CHECKS {
            self.set_enabled(id, idle);
        }
        for id in [
            startup::ST_MUMU_PATH,
            startup::ST_MUMU_BROWSE,
            startup::ST_BRIDGE_INDEX,
            startup::ST_SCREENSHOT,
            startup::ST_REPORT,
            startup::ST_TAB_GENERAL,
        ] {
            self.set_enabled(id, idle);
        }
        self.set_enabled(startup::ST_TAB_ADVANCED, false);
        self.set_enabled(WALLPAPER_BROWSE, idle);
        self.set_enabled(
            WALLPAPER_CLEAR,
            idle && (self.wallpaper_saved.get() || self.wallpaper.borrow().is_some()),
        );
        for id in OPACITY_BUTTONS {
            self.set_enabled(id, idle);
        }
        let selected = self.selected();
        self.update_status(selected.as_ref());
        self.set_enabled(DIAGNOSE, idle && selected.is_some());
        self.enable_picker(idle);
        let ready =
            selected.is_some_and(|d| d.state == "device") && self.picker.app.get().is_some();
        let focus = self.focus_task.get();
        let sortie_mode = self.sortie_mode.get();
        self.enable_info(idle, ready);
        let on_daily = self.tab.get() == PAGE_DAILY;
        let on_battle = self.tab.get() == PAGE_BATTLE;
        self.set_enabled(QUICK_PET, idle && ready && on_battle);
        self.set_enabled(QUICK_STORY, idle && ready && on_battle);
        self.set_enabled(
            QUICK_STOP,
            on_battle && self.task_kind.get() == 10 && !self.push_stop.load(Ordering::Acquire),
        );
        let count = self.daily.runnable_count(sortie_mode);
        let valid_update = self.valid_updates();
        let runnable =
            count > 0 && valid_update && (!check_state(CHECK_SORTIE) || sortie_mode.available());
        self.enable_update(idle, ready);
        if countdown {
            self.set(LOGIN, "取消电脑关机");
        } else {
            self.set(LOGIN, &format!("运行所选任务（{count}）"));
        }
        self.set_enabled(LOGIN, countdown || (idle && ready && runnable && on_daily));
        let editing_sortie = (on_daily && focus == 3) || on_battle;
        for id in SORTIE_MODE_CONTROLS {
            self.set_enabled(id, idle && editing_sortie);
        }
        let story_controls = editing_sortie && sortie_mode == SortieMode::Story;
        for id in SORTIE_DIFF_CONTROLS
            .into_iter()
            .chain(SORTIE_TARGET_CONTROLS)
        {
            self.set_enabled(id, idle && story_controls);
        }
        self.set_enabled(
            SORTIE_ACTION,
            idle && ready && editing_sortie && sortie_mode.available(),
        );
        self.set_enabled(REFRESH, idle);
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }

    unsafe fn reset_devices(&self) {
        self.discard.set(true);
        self.devices.borrow_mut().clear();
        self.clear_picker();
        SendMessageW(self.control(DEVICES), LB_RESETCONTENT, 0, 0);
        if (self.tab.get() == PAGE_DAILY && self.focus_task.get() == 0)
            || (self.tab.get() == PAGE_SETTINGS && self.settings_section.get() == NAV_CONNECTION)
        {
            self.show(DEVICES, true);
            self.show(DEV_EMPTY, true);
        }
        InvalidateRect(self.hwnd, ptr::null(), 0);
        self.enable_actions();
    }

    unsafe fn reset_port_options(&self) {
        SendMessageW(self.control(PORT), CB_RESETCONTENT, 0, 0);
    }

    unsafe fn connection_feedback(&self, message: &str) {
        self.set(CONNECTION_STATUS, message);
        if self.startup_panel_active() {
            self.set(startup::ST_STATUS, message);
        }
        self.append_log(message);
    }

    unsafe fn append_log(&self, message: &str) {
        let mut now = mem::zeroed::<SYSTEMTIME>();
        GetLocalTime(&mut now);
        let prefix = format!("[{:02}:{:02}:{:02}] ", now.wHour, now.wMinute, now.wSecond);
        {
            let mut lines = self.log_lines.borrow_mut();
            if lines.len() >= LOG_LIMIT {
                let drop = lines.len() + 1 - LOG_LIMIT;
                lines.drain(0..drop);
            }
            for line in message.lines() {
                lines.push(format!("{prefix}{line}"));
            }
        }
        self.flush_log();
        if let Some(root) = portable_root() {
            let file = root.join("logs").join("MaaXXL.log");
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut out) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file)
            {
                use std::io::Write;
                for line in message.lines() {
                    let _ = writeln!(out, "{prefix}{line}");
                }
            }
        }
    }

    unsafe fn flush_log(&self) {
        let hwnd = self.control(LOG);
        if hwnd.is_null() {
            return;
        }
        let text = self.log_lines.borrow().join("\r\n");
        SetWindowTextW(hwnd, wide(&text).as_ptr());
        let end = text.encode_utf16().count();
        SendMessageW(hwnd, EM_SETSEL_RAW, end, end as isize);
        SendMessageW(hwnd, EM_SCROLLCARET_RAW, 0, 0);
    }

    unsafe fn command(&self, id: usize, event: u32) {
        if self.tab.get() == PAGE_SETTINGS && event == 0 && SETTINGS_NAV.contains(&id) {
            let previous = self.settings_section.replace(id);
            if previous != id {
                for nav in SETTINGS_NAV {
                    if nav == previous || nav == id {
                        InvalidateRect(self.control(nav), ptr::null(), 0);
                    }
                }
                self.layout();
            }
            return;
        }
        if event == 0
            && matches!(
                id,
                INFO_START | INFO_ITEMS | INFO_OUTFITS | INFO_CURRENT | INFO_CLEAR | INFO_STOP
            )
        {
            self.info_command(id);
            return;
        }
        // Disabled controls can still receive queued notifications and programmatic edits.
        if id == QUICK_STOP
            && event == 0
            && self.tab.get() == PAGE_BATTLE
            && self.task_kind.get() == 10
        {
            self.push_stop.store(true, Ordering::Release);
            self.quick_message("正在停止推图，已发出的游戏操作无法撤回。");
            self.enable_actions();
            return;
        }
        if self.shutdown.active() && id == LOGIN && event == 0 {
            self.cancel_shutdown();
            return;
        }
        if (self.pending.borrow().is_some() || self.shutdown.active() || self.updates.busy())
            && !TABS.contains(&id)
            && id != CLEAR
        {
            if matches!(id, INSTANCE | APPLICATION | ROLE) && event == CBN_SELCHANGE {
                self.sync_picker();
            }
            if let Some(run) = self.active.borrow().as_ref() {
                if id == DONE_LABEL && event == CBN_SELCHANGE {
                    if let Some(action) = run.completion {
                        self.choose_option(DONE_LABEL, action as usize);
                    }
                }
                if id == PATH && event == EN_CHANGE && self.text(PATH) != run.path {
                    self.set(PATH, &run.path);
                }
                if id == DEVICES && event == LBN_SELCHANGE {
                    if let Some(i) = self.devices.borrow().iter().position(|d| d == &run.device) {
                        SendMessageW(self.control(DEVICES), LB_SETCURSEL, i, 0);
                    }
                }
            }
            return;
        }
        match (id, event) {
            (
                PROGRAM_CHECK | PROGRAM_LOCAL | PROGRAM_APPLY | RESOURCES_CHECK | RESOURCES_LOCAL
                | RESOURCES_APPLY | RESTORE_RESOURCES,
                0,
            ) => self.update_command(id),
            (TAB_DAILY, 0) => self.set_tab(PAGE_DAILY),
            (TAB_BATTLE, 0) => self.set_tab(PAGE_BATTLE),
            (TAB_TOOLS, 0) => self.set_tab(PAGE_TOOLS),
            (TAB_SETTINGS, 0) => self.set_tab(PAGE_SETTINGS),
            (
                startup::ST_CLIENT | startup::ST_PROFILE | startup::ST_TOUCH,
                CBN_SELCHANGE | CBN_SELENDOK,
            ) => {
                if event == CBN_SELENDOK
                    || SendMessageW(self.control(id), CB_GETDROPPEDSTATE, 0, 0) == 0
                {
                    match id {
                        startup::ST_CLIENT => self.startup_client_changed(),
                        startup::ST_PROFILE => self.startup_profile_changed(),
                        _ => self.startup_touch_changed(),
                    }
                }
            }
            (startup::ST_LAUNCH | startup::ST_ENHANCE | startup::ST_BRIDGE, 0) => {
                self.startup_toggle(id)
            }
            (startup::ST_MUMU_PATH, EN_CHANGE) => self.startup_mumu_path_changed(),
            (startup::ST_BRIDGE_INDEX, EN_CHANGE) => self.startup_bridge_index_changed(),
            (startup::ST_MUMU_BROWSE, 0) => self.startup_choose_mumu(),
            (startup::ST_SCREENSHOT, 0) => self.startup_screenshot(),
            (startup::ST_REPORT, 0) => self.startup_report(),
            (id, 0)
                if UPDATE_OPTIONS.contains(&id)
                    || EXTRA_CHECKS.contains(&id)
                    || matches!(id, UPDATE_GENERAL | UPDATE_ADV | UPDATE_RUN) =>
            {
                self.edit_update(id)
            }
            (UPDATE_NAME | NAMES, EN_CHANGE) => self.edit_update(id),
            (id, 0) if MARKET_OPTION_IDS.contains(&id) => {
                let checked = !check_state(id);
                set_check_state(id, checked);
                InvalidateRect(self.control(id), ptr::null(), 1);
                let text = if checked {
                    format!(
                        "已开启市集购买项：{}（每类至多购买 1 件）。",
                        market_option_label(id)
                    )
                } else {
                    format!("已关闭市集购买项：{}。", market_option_label(id))
                };
                self.append_log(&text);
                self.enable_actions();
            }
            (ADD_TASK, CBN_DROPDOWN | CBN_CLOSEUP | CBN_SETFOCUS | CBN_KILLFOCUS) => {
                InvalidateRect(self.control(ADD_TASK), ptr::null(), 0);
            }
            (ADD_TASK, CBN_SELENDOK) if self.tab.get() == PAGE_DAILY => self.add_task(),
            (id, 0) if removed_index(id).is_some() && self.tab.get() == PAGE_DAILY => {
                if let Some(i) = removed_index(id) {
                    self.remove_task(i);
                }
            }
            (id, 0) if task_index(id).is_some() => {
                let Some(index) = task_index(id).filter(|&i| self.daily.includes(i)) else {
                    return;
                };
                {
                    let checked = !check_state(id);
                    set_check_state(id, checked);
                    InvalidateRect(self.control(id), ptr::null(), 1);
                    let name = self.row_name(index);
                    let text = if checked {
                        format!("已勾选“{name}”。")
                    } else if self.daily.runnable_count(self.sortie_mode.get()) > 0 {
                        format!("已取消勾选“{name}”；其他已勾选任务仍会继续执行。")
                    } else {
                        format!("已取消勾选“{name}”；运行任务已禁用。")
                    };
                    self.append_log(&text);
                }
                self.set_focus_task(index);
            }
            (ALL | NONE, 0) => {
                let mut names = Vec::new();
                for index in self.daily.runnable() {
                    let check = TASK_CONTROLS[index];
                    set_check_state(check, id == ALL);
                    if self.visible_controls.get()[check] {
                        InvalidateRect(self.control(check), ptr::null(), 0);
                    }
                    names.push(self.row_name(index));
                }
                if id == ALL && !names.is_empty() {
                    self.append_log(&format!("已全选可执行任务（{}）。", names.join("、")));
                } else if id == NONE {
                    self.append_log("已清空任务勾选。");
                }
                self.enable_actions();
            }
            (id, 0) if mode_from_control(id).is_some() => {
                if let Some(mode) = mode_from_control(id) {
                    self.sortie_mode.set(mode);
                    self.refresh_sortie_detail();
                    self.append_log(&format!("出击模式已选择“{}”。", mode.label()));
                    if mode == SortieMode::Story {
                        let diff = self.sortie_difficulty.get();
                        self.append_log(&format!(
                            "主线难度：“{}”（刷取{}），目标关卡：{}。",
                            diff.label(),
                            diff.reward_label(),
                            self.sortie_target_desc()
                        ));
                    }
                    if !mode.available() {
                        self.append_log(&sortie::unsupported_reason(mode));
                    }
                    self.layout();
                    for control in SORTIE_MODE_CONTROLS.into_iter().chain(SORTIE_DIFF_CONTROLS) {
                        InvalidateRect(self.control(control), ptr::null(), 1);
                    }
                    InvalidateRect(self.control(SORTIE_ACTION), ptr::null(), 1);
                    self.enable_actions();
                }
            }
            (id, 0) if diff_from_control(id).is_some() => {
                if let Some(diff) = diff_from_control(id) {
                    self.sortie_difficulty.set(diff);
                    self.refresh_sortie_detail();
                    self.append_log(&format!(
                        "主线难度已选择“{}”（刷取{}）。",
                        diff.label(),
                        diff.reward_label()
                    ));
                    for control in SORTIE_DIFF_CONTROLS {
                        InvalidateRect(self.control(control), ptr::null(), 1);
                    }
                    InvalidateRect(self.control(DETAIL_BODY), ptr::null(), 1);
                    self.enable_actions();
                }
            }
            (SORTIE_CHAPTER | SORTIE_STAGE, EN_CHANGE) => {
                if (self.focus_task.get() == 3 || self.tab.get() == PAGE_BATTLE)
                    && self.sortie_mode.get() == SortieMode::Story
                {
                    self.refresh_sortie_detail();
                }
            }
            (QUICK_STORY, 0) if self.tab.get() == PAGE_BATTLE => {
                if let Some(d) = self.selected().filter(|d| d.state == "device") {
                    self.push_stop.store(false, Ordering::Release);
                    let (send, receive) = mpsc::channel();
                    self.start(Request::Push(d, self.push_stop.clone(), send));
                    if self.task_kind.get() == 10 {
                        self.push_events.replace(Some(receive));
                    }
                }
            }
            (QUICK_PET, 0) if self.tab.get() == PAGE_BATTLE => {
                if let Some(d) = self.selected().filter(|d| d.state == "device") {
                    self.start(Request::Pet(d));
                }
            }
            (SORTIE_ACTION, 0)
                if (self.tab.get() == PAGE_DAILY && self.focus_task.get() == 3)
                    || self.tab.get() == PAGE_BATTLE =>
            {
                if let Some(d) = self.selected() {
                    if d.state == "device" {
                        let mode = self.sortie_mode.get();
                        if mode.available() {
                            match self.sortie_settings() {
                                Ok(settings) => self.start(Request::Sortie(d, settings)),
                                Err(error) => self.append_log(&format!("失败：{error}")),
                            }
                        } else {
                            self.append_log(&format!("失败：{}", sortie::unsupported_reason(mode)));
                        }
                    }
                }
            }
            (PORT, CBN_DROPDOWN | CBN_CLOSEUP | CBN_SETFOCUS | CBN_KILLFOCUS) => {
                InvalidateRect(self.control(PORT), ptr::null(), 0);
                InvalidateRect(self.hwnd, ptr::null(), 0);
            }
            (INSTANCE | APPLICATION | ROLE, CBN_SELCHANGE | CBN_SELENDOK) => {
                if event == CBN_SELENDOK
                    || SendMessageW(self.control(id), CB_GETDROPPEDSTATE, 0, 0) == 0
                {
                    self.change_picker(id);
                }
            }
            (PORT, CBN_SELCHANGE | CBN_EDITCHANGE) => {
                self.clear_device_selection();
            }
            (AUTO_DETECT, 0) => {
                let enabled = !check_state(AUTO_DETECT);
                if save_auto_detect(enabled).is_err() {
                    self.connection_feedback(
                        "无法保存自动检测设置，已保留原状态。请检查配置目录权限。",
                    );
                    return;
                }
                set_check_state(AUTO_DETECT, enabled);
                InvalidateRect(self.hwnd, ptr::null(), 1);
                InvalidateRect(self.control(AUTO_DETECT), ptr::null(), 1);
                if !enabled {
                    self.connection_feedback(
                        "自动检测已关闭。请确认 ADB 路径后刷新，或手动连接端口。",
                    );
                } else if self.startup_panel_active() {
                    self.refresh_mumu();
                } else if self.manual_path.get()
                    || !self.text(PORT).is_empty()
                    || self.selected().is_some()
                {
                    self.connection_feedback(
                        "自动检测已开启，已保留当前连接设置。清空路径后刷新可重新查找 MuMu。",
                    );
                } else {
                    self.refresh_mumu();
                }
            }
            (PATH, EN_CHANGE) => {
                self.manual_path.set(!self.text(PATH).trim().is_empty());
                self.set(PORT, "");
                self.reset_port_options();
                self.reset_devices();
                self.connection_feedback("ADB 路径已更改，请确认后刷新设备列表。");
            }
            (BROWSE, 0) => {
                if let Some(path) = self.choose() {
                    self.set(PATH, &path.to_string_lossy());
                }
            }
            (WALLPAPER_BROWSE, 0) => {
                if let Some(path) = self.choose_wallpaper() {
                    self.set_wallpaper(Some(path));
                }
            }
            (WALLPAPER_CLEAR, 0) => self.set_wallpaper(None),
            (id, 0) if opacity_from_control(id).is_some() => {
                if self.tab.get() == PAGE_SETTINGS && self.settings_section.get() == NAV_WALLPAPER {
                    if let Some(level) = opacity_from_control(id) {
                        self.set_ui_transparency(level);
                    }
                }
            }
            (DEVICES, LBN_SELCHANGE) => self.select_device(),
            (REFRESH, 0) => self.start(Request::Refresh),
            (CONNECT, 0) => self.start(Request::Connect(self.text(PORT))),
            (DIAGNOSE, 0) => {
                if let Some(d) = self.selected() {
                    self.start(Request::Diagnose(d));
                }
            }
            (LOGIN, 0) if self.tab.get() == PAGE_DAILY => {
                if let Some(d) = self.selected() {
                    if d.state == "device" {
                        match self.build_checked_requests(&d) {
                            Ok(requests) if requests.is_empty() => {
                                self.append_log("请先勾选至少一个可运行的任务。");
                            }
                            Ok(requests) => {
                                let path = self.text(PATH);
                                let path = path.trim().trim_matches('"').to_string();
                                if path.is_empty() {
                                    self.append_log("请先选择本机 adb.exe 的完整路径。");
                                    self.enable_actions();
                                } else {
                                    self.start_batch(requests, path, Some(self.completion()));
                                }
                            }
                            Err(error) => self.append_log(&format!("失败：{error}")),
                        }
                    }
                }
            }
            (CLEAR, 0) if self.tab.get() == PAGE_DAILY => {
                self.log_lines.borrow_mut().clear();
                self.flush_log();
            }
            _ => {}
        }
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }

    fn info_request(&self, device: &Device, i: usize, mut options: ScanOptions) -> Request {
        options.name = self.row_name(i);
        Request::Info(device.clone(), options, None)
    }

    unsafe fn build_checked_requests(&self, device: &Device) -> Result<Vec<Request>, String> {
        let mut requests = Vec::new();
        for index in self.daily.selected() {
            match index {
                0 => requests.push(Request::Login(device.clone())),
                3 => {
                    let mode = self.sortie_mode.get();
                    if !mode.available() {
                        return Err(sortie::unsupported_reason(mode));
                    }
                    requests.push(Request::Sortie(device.clone(), self.sortie_settings()?));
                }
                1 => requests.push(Request::Guild(device.clone())),
                2 => requests.push(Request::Pet(device.clone())),
                4 => requests.push(Request::Work(device.clone())),
                5 => requests.push(Request::Summon(device.clone())),
                6 => requests.push(Request::Quest(device.clone())),
                7 => requests.push(Request::Market(device.clone(), market_options_from_state())),
                8 => requests.push(Request::Sausage(device.clone())),
                i if update_slot(i) => {
                    let opts = self
                        .update_options(i)
                        .filter(ScanOptions::valid)
                        .ok_or("请检查组件的识别范围。")?;
                    requests.push(self.info_request(device, i, opts));
                }
                _ => {}
            }
        }
        Ok(requests)
    }

    unsafe fn start_batch(
        &self,
        requests: Vec<Request>,
        path: String,
        completion: Option<Completion>,
    ) {
        if requests.is_empty() || self.pending.borrow().is_some() {
            return;
        }
        let Some(device) = requests.first().and_then(Request::task_device) else {
            return;
        };
        let Some(app) = self.picker.app.get() else {
            self.connection_feedback("请明确选择目标应用后再运行。");
            return;
        };
        if requests.len() > 1 {
            let names = requests
                .iter()
                .filter_map(Request::task_name)
                .collect::<Vec<_>>();
            self.append_log(&format!(
                "任务队列开始：共 {} 项，依次执行 {}；任一任务失败将停止后续任务。",
                requests.len(),
                names.join(" → ")
            ));
        }
        self.append_log(&format!(
            "本轮目标：{}（{}）。",
            self.target_label(device),
            app.package
        ));
        if let Some(action) = completion.filter(|c| *c != Completion::Stay) {
            self.append_log(&format!("全部任务成功后将执行“{}”。", action.label()));
        }
        self.active.replace(Some(ActiveRun {
            completion,
            app,
            device: device.clone(),
            path: self.text(PATH),
            tasks: requests
                .iter()
                .filter_map(Request::task_name)
                .map(str::to_owned)
                .collect(),
            purchases: requests
                .iter()
                .find_map(|request| match request {
                    Request::Market(_, options) => Some(purchase_labels(options).len()),
                    _ => None,
                })
                .unwrap_or(0),
        }));
        let program = PathBuf::from(path);
        let mut queue: VecDeque<(Request, PathBuf)> = requests
            .into_iter()
            .map(|request| (request, program.clone()))
            .collect();
        if let Some((first, first_program)) = queue.pop_front() {
            *self.queue.borrow_mut() = queue;
            self.launch(first, first_program);
        }
    }

    unsafe fn refresh_mumu(&self) {
        let Some(path) = find_adb().filter(|path| ports::is_mumu(path)) else {
            self.connection_feedback("未检测到已注册的 MuMu，请确认本机 adb.exe 路径后刷新。");
            return;
        };
        if self.text(PATH) != path.to_string_lossy() {
            self.set(PATH, &path.to_string_lossy());
            self.manual_path.set(false);
        }
        self.launch(Request::Refresh, path);
    }

    unsafe fn start(&self, request: Request) {
        if self.pending.borrow().is_some() {
            return;
        }
        self.queue.borrow_mut().clear();
        let path = self.text(PATH);
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            if matches!(request, Request::Refresh) && check_state(AUTO_DETECT) {
                self.refresh_mumu();
                return;
            }
            self.connection_feedback("请先选择本机 adb.exe 的完整路径。");
            self.enable_actions();
            return;
        }
        if request.task_device().is_some() {
            self.start_batch(vec![request], path.to_owned(), None);
        } else {
            self.launch(request, PathBuf::from(path));
        }
    }

    unsafe fn launch(&self, mut request: Request, program: PathBuf) {
        if self.pending.borrow().is_some() {
            return;
        }
        let task_kind = match &request {
            Request::Login(..) => 1u8,
            Request::Market(..) => 2u8,
            Request::Sortie(..) => 3u8,
            Request::Summon(..) => 4u8,
            Request::Quest(..) => 5u8,
            Request::Guild(..) => 8u8,
            Request::Pet(..) => 9u8,
            Request::Push(..) => 10u8,
            Request::Work(..) => 6u8,
            Request::Sausage(..) => 7u8,
            _ => 0u8,
        };
        let start_msg = match &request {
            Request::Info(_,opts,..)=>format!("{} · 正在执行{}",opts.name,update_label(opts.roles,opts.bag)),
            Request::CloseGame(d) => format!("正在核对 {} 的目标应用并关闭游戏…", d.serial),
            Request::Refresh => "正在刷新设备列表…".to_string(),
            Request::Connect(port) => {
                format!("正在连接端口 {}…", port.trim())
            }
            Request::Apps(d) => format!("已选择 {}，正在读取 XXL 应用…", d.serial),
            Request::Diagnose(d) => format!("正在诊断 {}…", d.serial),
            Request::Login(d) => {
                format!("运行任务“登录”：{}（最长等待 120 秒）", d.serial)
            }
            Request::Market(d, options) => {
                let picked = purchase_labels(options);
                let picked = if picked.is_empty() {
                    "仅免费领取".to_string()
                } else {
                    picked.join("、")
                };
                format!("运行任务“市集”：{}（免费领取；付费项：{picked}）", d.serial)
            }
            Request::Sortie(d, settings) => {
                let mut label = settings.mode.label().to_string();
                if settings.mode == SortieMode::Story {
                    let target = match settings.story_target {
                        Some(target) => format!("关卡 {}", target.label()),
                        None => "自动选择".to_string(),
                    };
                    label.push_str(&format!(
                        " · {}难度 · 刷取{} · {}",
                        settings.story_difficulty.label(),
                        settings.story_difficulty.reward_label(),
                        target
                    ));
                }
                format!(
                    "运行任务“出击（{}）”：{}（最长等待 600 秒）",
                    label, d.serial
                )
            }
            Request::Summon(d) => format!(
                "运行任务“召唤”：{}（常驻召唤每日免费单抽，最多 1 次）",
                d.serial
            ),
            Request::Quest(d) => format!(
                "运行任务“任务”：{}（先领取进度 20 体力宝箱，再点击一次“一键领取”；最长等待 150 秒）",
                d.serial
            ),
            Request::Work(d) => format!(
                "运行任务“打工”：{}（先识别并执行一键领取，再识别并执行一键打工）",
                d.serial
            ),
            Request::Push(..) => "开始连续推图。仅普通主线 NEW 关卡，跳过剧情，只用现有体力，不速通、不补充。".to_owned(),
            Request::Pet(d) => format!("运行任务“培欲”：{}（只结算全部已配置房间的契合度，不消耗 PLAY）",d.serial),
            Request::Guild(d) => format!(
                "运行任务“公会”：{}（已加入时确认每日签到收据并领取一次达标档位奖励；未加入或入口无响应时跳过；不许愿、不捐献）",
                d.serial
            ),
            Request::Sausage(d) => format!(
                "运行任务“香肠伯”：{}（免费掷骰拼一波领取一次体力，最长等待 120 秒）",
                d.serial
            ),
            Request::Screenshot(d, capture) => {
                if matches!(capture, Some(Ok(_))) {
                    format!("正在通过 MuMu 截屏增强测试 {} 的截图…", d.serial)
                } else {
                    format!("正在通过 ADB 测试 {} 的截图…", d.serial)
                }
            }
        };

        let auto_detect = check_state(AUTO_DETECT);
        if matches!(request, Request::Refresh) {
            let manual_port = self.text(PORT);
            self.reset_port_options();
            self.set(PORT, if auto_detect { "" } else { &manual_port });
        }
        if matches!(request, Request::Refresh | Request::Connect(_)) {
            self.reset_devices();
        }
        if matches!(
            request,
            Request::Refresh | Request::Connect(_) | Request::Diagnose(_) | Request::Apps(_)
        ) {
            self.set(CONNECTION_STATUS, &start_msg);
        }
        self.append_log(&start_msg);
        let adb = Adb(Program(program));
        let target = self.active.borrow().as_ref().map(|run| run.app);
        let target_device = request.task_device().cloned().or_else(|| self.selected());
        let options = self.startup_run_options(target_device.as_ref());
        let (send, receive) = mpsc::channel();
        if SetTimer(self.hwnd, TIMER, 40, None) == 0 {
            self.queue.borrow_mut().clear();
            self.clear_run();
            self.append_log("无法启动状态检查，请重试。");
            self.enable_actions();
            return;
        }
        self.discard.set(false);
        self.task_kind.set(task_kind);
        if task_kind == 10 || (task_kind == 9 && self.tab.get() == PAGE_BATTLE) {
            self.quick_status.replace(start_msg.clone());
            self.refresh_sortie_detail();
        }
        self.login_started.set(if task_kind != 0 {
            Some(Instant::now())
        } else {
            None
        });
        self.login_shown_secs.set(0);
        if let Request::Info(_, mode, channel) = &mut request {
            *channel = Some(self.begin_info(maa_xxl::user_info::Mode::Daily {
                roles: mode.roles,
                bag: mode.bag,
            }));
        }
        self.pending.replace(Some(receive));
        self.enable_actions();
        // A dropped receiver discards the result. No HWND or pointer crosses threads.
        if thread::Builder::new()
            .spawn(move || {
                let _ = send.send(request.run(adb, auto_detect, target, options));
            })
            .is_err()
        {
            self.poll();
        }
    }

    unsafe fn quick_message(&self, line: &str) {
        self.append_log(line);
        self.quick_status.replace(line.to_owned());
        if self.tab.get() == PAGE_BATTLE {
            self.refresh_sortie_detail();
        }
    }

    unsafe fn push_progress(&self) {
        if let Some(events) = self.push_events.borrow().as_ref() {
            for line in events.try_iter() {
                self.quick_message(&line);
            }
        }
    }

    unsafe fn poll(&self) {
        self.push_progress();
        self.info_progress();
        let outcome = match self.pending.borrow().as_ref().map(Receiver::try_recv) {
            None => return,
            Some(Err(TryRecvError::Empty)) => {
                self.login_progress();
                return;
            }
            Some(Err(TryRecvError::Disconnected)) => Err("后台任务未完成，请重试。".into()),
            Some(Ok(value)) => value,
        };
        let mut failed = outcome.is_err();
        KillTimer(self.hwnd, TIMER);
        self.pending.take();
        self.login_started.set(None);
        self.login_shown_secs.set(0);
        self.push_progress();
        self.push_events.take();
        if self.task_kind.get() == 10 && !matches!(outcome, Ok(Response::Push(..))) {
            self.quick_status
                .replace("推图已中断，请查看日常日志并核对游戏画面。".to_string());
            self.refresh_sortie_detail();
        }
        self.task_kind.set(0);
        let changed = self.active.borrow().as_ref().is_some_and(|run| {
            self.selected().as_ref() != Some(&run.device)
                || self.text(PATH) != run.path
                || self.picker.app.get() != Some(run.app)
        });
        if changed || matches!(outcome, Ok(Response::TargetLost(_))) {
            if let Ok(Response::TargetLost(reason)) = &outcome {
                self.append_log(reason);
            }
            self.clear_run();
            self.reset_devices();
            self.set(PORT, "");
            self.connection_feedback(
                "设备无法确认，后续任务已取消，当前项结果待核对。请刷新并重新选择设备。",
            );
        }
        self.finish_info(&outcome, self.discard.get() || changed);
        if self.discard.get() {
            self.append_log("选择已变化，上一条结果已丢弃。");
        } else {
            match outcome {
                Err(error) if self.active.borrow().is_none() => {
                    self.connection_feedback(&format!("失败：{error}"));
                }
                Err(error) => self.append_log(&format!("失败：{error}")),
                Ok(Response::Info(result)) => {
                    failed = result.is_err();
                    match result {
                        Ok(note) => self.append_log(&format!("{note}结果可在工具页对应分类查看。")),
                        Err(reason) => self.append_log(&format!("识别已停止：{reason}")),
                    }
                }
                Ok(Response::Devices(list, connected)) => self.populate(list, connected),
                Ok(Response::Apps(device, apps)) if self.selected().as_ref() == Some(&device) => {
                    match apps {
                        Ok(apps) => self.populate_apps(&device, apps),
                        Err(error) => {
                            self.app_unavailable();
                            self.connection_feedback(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Version(d, v)) if self.selected().as_ref() == Some(&d) => {
                    let hint = if v.api < MIN_API {
                        "系统版本过低，登录需要 Android 10（API 29）或以上。"
                    } else {
                        "连接检查通过。"
                    };
                    self.connection_feedback(&format!(
                        "{} · Android {} · API {} · {hint}",
                        d.serial, v.release, v.api
                    ));
                }
                Ok(Response::CloseGame(d)) if self.selected().as_ref() == Some(&d) => {
                    self.append_log(&format!(
                        "已发送关闭游戏请求，仅针对 {} 的所选应用。",
                        d.serial
                    ));
                }
                Ok(Response::Login(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    self.append_log(&format!(
                        "登录流程完成：已进入 XXL 游戏大厅（{}×{}）。",
                        outcome.frame.width, outcome.frame.height
                    ));
                    self.append_log(&format!(
                        "本次启动：{}（{}）。",
                        match outcome.package {
                            login::OFFLINE_PACKAGE => "XXL 离线版",
                            profiles::OFFPLUS_PACKAGE => "XXL offplus",
                            _ => "XXL 正式版",
                        },
                        outcome.package
                    ));
                    self.append_log(&format!(
                        "用时 {:.1} 秒，更新确认点击 {} 次，点击 TAP TO START {} 次，弹窗点击 {} 次，弹窗返回 {} 次。",
                        outcome.elapsed.as_secs_f64(),
                        outcome.update_taps,
                        outcome.title_taps,
                        outcome.popup_taps,
                        outcome.popup_backs
                    ));
                }
                Ok(Response::Market(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    let bought = outcome
                        .notes
                        .iter()
                        .filter(|n| n.starts_with("已购买"))
                        .map(|n| n.trim_end_matches('。'))
                        .collect::<Vec<_>>()
                        .join("；");
                    self.append_log(&format!(
                        "市集流程完成：领取免费商品 {} 件，购买付费铃铛 {} 件，跳过 {} 项。",
                        outcome.free_claimed, outcome.paid_bought, outcome.skipped
                    ));
                    for note in &outcome.notes {
                        self.append_log(&format!("· {note}"));
                    }
                    if !bought.is_empty() {
                        self.append_log(&format!("本轮已购买：{bought}。"));
                    }
                    self.append_log(&format!(
                        "用时 {:.1} 秒。",
                        outcome.elapsed_ms as f64 / 1000.0
                    ));
                }
                Ok(Response::Work(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    self.append_log(&format!(
                        "打工流程完成：执行一键领取 {} 次，执行一键打工 {} 次。",
                        outcome.claim_actions, outcome.work_actions
                    ));
                    for note in &outcome.notes {
                        self.append_log(&format!("· {note}"));
                    }
                    self.append_log(&format!(
                        "用时 {:.1} 秒。",
                        outcome.elapsed_ms as f64 / 1000.0
                    ));
                }
                Ok(Response::Sortie(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    match outcome {
                        Ok(outcome) => {
                            self.append_log(&format!(
                                "出击流程完成：{}（{}×{}）。",
                                sortie_summary(&outcome),
                                outcome.frame.width,
                                outcome.frame.height
                            ));
                            self.append_log(&format!(
                                "用时 {:.1} 秒，补充能量 {} 次（道具 {} 次、钻石 {} 次）。",
                                outcome.elapsed.as_secs_f64(),
                                outcome.refills,
                                outcome.item_refills,
                                outcome.gem_refills
                            ));
                        }
                        Err(error) => {
                            failed = true;
                            self.append_log(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Quest(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    match outcome {
                        Ok(outcome) => {
                            let chest = if outcome.chest20_claimed {
                                if outcome.chest20_initially_claimed {
                                    "进度 20 体力宝箱此前已领取，已跳过"
                                } else {
                                    "已领取进度 20 体力宝箱（20 体力）"
                                }
                            } else {
                                "进度 20 体力宝箱未领取"
                            };
                            let onekey = if outcome.onekey_clicked {
                                if outcome.onekey_reward_popup {
                                    "一键领取已点击并识别到奖励弹层"
                                } else {
                                    "一键领取已点击（当前无可领取奖励）"
                                }
                            } else {
                                "一键领取未点击"
                            };
                            self.append_log(&format!("任务流程完成：{chest}；{onekey}。"));
                            for note in &outcome.notes {
                                self.append_log(&format!("· {note}"));
                            }
                            self.append_log(&format!(
                                "用时 {:.1} 秒。",
                                outcome.elapsed.as_secs_f64()
                            ));
                        }
                        Err(error) => {
                            failed = true;
                            self.append_log(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Push(d, result)) if self.selected().as_ref() == Some(&d) => {
                    match result {
                        Ok(line) => self.quick_message(&line),
                        Err(reason) => {
                            failed = true;
                            self.quick_message(&format!("推图停止：{reason}"));
                        }
                    }
                }
                Ok(Response::Pet(d, result)) if self.selected().as_ref() == Some(&d) => {
                    match result {
                        Ok(Settlement::Claimed) => {
                            self.quick_message("培欲完成：契合度已结算 1 次，已回大厅。")
                        }
                        Ok(Settlement::Empty) => {
                            self.quick_message("培欲跳过：暂无可结算契合度，已回大厅。")
                        }
                        Err(error) => {
                            failed = true;
                            self.quick_message(&format!("培欲失败：{error}"));
                        }
                    }
                }
                Ok(Response::Guild(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    match outcome {
                        Ok(outcome) => {
                            if let Some(reason) = &outcome.skipped_reason {
                                self.append_log(&format!("公会流程跳过：{reason}"));
                            } else {
                                self.append_log(&format!(
                                    "公会流程完成：签到确认 {} 次，一键领取 {} 次。",
                                    outcome.sign_actions, outcome.claim_actions
                                ));
                            }
                            for note in &outcome.notes {
                                self.append_log(&format!("· {note}"));
                            }
                            self.append_log(&format!(
                                "用时 {:.1} 秒。",
                                outcome.elapsed_ms as f64 / 1000.0
                            ));
                        }
                        Err(error) => {
                            failed = true;
                            self.append_log(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Summon(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    match outcome {
                        Ok(outcome) => {
                            let summary = match outcome.status {
                                SummonStatus::Summoned => "已完成常驻召唤每日免费单抽 1 次",
                                SummonStatus::AlreadyUsed => "今日免费次数已用，未进行召唤",
                                SummonStatus::Resumed => "已收尾上次中断的召唤画面，未消耗新的次数",
                            };
                            self.append_log(&format!("召唤流程完成：{summary}。"));
                            for note in &outcome.notes {
                                self.append_log(&format!("· {note}"));
                            }
                            self.append_log(&format!(
                "用时 {:.1} 秒，免费单抽点击 {} 次，揭示点击 {} 次，结果关闭 {} 次。",
                outcome.elapsed_ms as f64 / 1000.0,
                outcome.free_taps,
                outcome.reveal_taps,
                outcome.close_taps
                            ));
                        }
                        Err(error) => {
                            failed = true;
                            self.append_log(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Sausage(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    match outcome {
                        Ok(outcome) => {
                            self.append_log(&format!(
                                "香肠伯流程完成：{} - {}（{}×{}）。",
                                outcome.status.label(),
                                outcome.status.summary(),
                                outcome.frame.width,
                                outcome.frame.height
                            ));
                            for note in &outcome.notes {
                                self.append_log(&format!("· {note}"));
                            }
                            self.append_log(&format!(
                                "用时 {:.1} 秒。",
                                outcome.elapsed.as_secs_f64()
                            ));
                        }
                        Err(error) => {
                            failed = true;
                            self.append_log(&format!("失败：{error}"));
                        }
                    }
                }
                Ok(Response::Screenshot(d, outcome)) => match outcome {
                    Ok(outcome) => {
                        let mode = if outcome.enhanced {
                            "MuMu 截屏增强"
                        } else {
                            "ADB"
                        };
                        self.startup_feedback(&format!(
                            "截图测试成功（{mode}）：{}×{}，已保存到 {}。",
                            outcome.width,
                            outcome.height,
                            outcome.path.display()
                        ));
                        self.append_log(&format!("已对设备 {} 执行截图测试（{mode}）。", d.serial));
                    }
                    Err(error) => {
                        failed = true;
                        self.startup_feedback(&format!("截图测试失败：{error}"));
                    }
                },
                _ => {
                    failed = true;
                    self.append_log("选择已变化，上一条结果已丢弃。");
                }
            }
        }
        if self.discard.get() {
            let remaining = {
                let mut queue = self.queue.borrow_mut();
                let remaining = queue.len();
                queue.clear();
                remaining
            };
            if remaining > 0 {
                self.append_log(&format!("已取消队列中剩余的 {remaining} 项任务。"));
            }
        } else if failed {
            let skipped = {
                let mut queue = self.queue.borrow_mut();
                let names = queue
                    .iter()
                    .filter_map(|(request, _)| request.task_name().map(str::to_owned))
                    .collect::<Vec<_>>();
                queue.clear();
                names
            };
            if !skipped.is_empty() {
                self.append_log(&format!("任务队列已停止，未执行：{}。", skipped.join("、")));
            }
        } else {
            let next = self.queue.borrow_mut().pop_front();
            if let Some((request, program)) = next {
                self.launch(request, program);
            } else {
                self.finish_daily();
            }
        }
        if self.pending.borrow().is_none() {
            self.clear_run();
        }
        self.discard.set(false);
        self.enable_actions();
    }

    unsafe fn login_progress(&self) {
        let Some(started) = self.login_started.get() else {
            return;
        };
        let secs = started.elapsed().as_secs();
        let bucket = secs / 5;
        if bucket > self.login_shown_secs.get() {
            self.login_shown_secs.set(bucket);
            if self.task_kind.get() == 2 {
                self.append_log(&format!("正在进行市集领取与购买…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 3 {
                self.append_log(&format!("正在进行出击流程…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 4 {
                self.append_log(&format!("正在进行召唤流程…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 5 {
                self.append_log(&format!("正在进行任务领取流程…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 6 {
                self.append_log(&format!("正在进行打工流程…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 7 {
                self.append_log(&format!("正在进行香肠伯体力领取…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 10 {
                self.append_log(&format!("正在核对主线进度…（已用时 {secs} 秒）"));
            } else if self.task_kind.get() == 9 {
                self.append_log(&format!(
                    "正在核对培欲契合度结算与返回状态…（已用时 {secs} 秒）"
                ));
            } else if self.task_kind.get() == 8 {
                self.append_log(&format!("正在进行公会签到与奖励领取…（已用时 {secs} 秒）"));
            } else {
                self.append_log(&format!(
                    "仍在等待 XXL 标题画面或游戏大厅…（已等待 {secs} 秒，最长 120 秒）"
                ));
            }
        }
    }

    unsafe fn populate(&self, result: Discovery, connected: bool) {
        let previous_port = self.text(PORT).trim().to_string();
        let automatic = !connected && check_state(AUTO_DETECT);
        let suggestion = result.suggestion();
        let Discovery {
            devices: list,
            instances,
            failed,
        } = result;
        let mut port_options = BTreeSet::new();
        port_options.extend(instances.iter().filter_map(|i| i.port));
        port_options.extend(list.iter().filter_map(|d| ports::local_port(&d.serial)));
        self.reset_port_options();
        for port in port_options {
            let label = wide(&port.to_string());
            SendMessageW(self.control(PORT), CB_ADDSTRING, 0, label.as_ptr() as isize);
        }
        if automatic {
            self.set(PORT, &suggestion.map(|p| p.to_string()).unwrap_or_default());
        } else if !previous_port.is_empty() {
            // An explicit connection or manual refresh must preserve the user's address.
            self.set(PORT, &previous_port);
        }
        let count = list.len();
        self.devices.replace(list);
        if !self.populate_instances(instances) {
            return;
        }
        if count > 0 {
            self.show(DEV_EMPTY, false);
        }
        if failed > 0 {
            self.connection_feedback(&format!(
                "已刷新，发现 {count} 台设备；{failed} 个 MuMu 端口未能连接，请检查模拟器后重试。"
            ));
        } else if count == 0 {
            self.connection_feedback(
                "未发现本机设备。请启动 MuMu 实例，或在“设置”中填写端口后点击“连接端口”。",
            );
        } else {
            let action = if connected {
                "端口已连接"
            } else {
                "已刷新"
            };
            self.connection_feedback(&format!("{action}，发现 {count} 台本机设备。"));
            let hint = if automatic && suggestion.is_some() {
                "端口已自动匹配。请选择目标实例后诊断或运行任务。"
            } else {
                "请选择目标实例，端口将随选择更新。"
            };
            self.append_log(hint);
        }
        self.layout();
        if self.startup_panel_active() && self.selected().is_none() {
            let position = self
                .devices
                .borrow()
                .iter()
                .position(|d| d.state == "device");
            if let Some(position) = position {
                SendMessageW(self.control(DEVICES), LB_SETCURSEL, position, 0);
                self.select_device();
            }
        }
    }
}

fn rect_of(b: B4) -> RECT {
    RECT {
        left: b.x,
        top: b.y,
        right: b.x + b.w,
        bottom: b.y + b.h,
    }
}

/// Packaged folder layout: the executable sits beside resource/, config/ and data/.
fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?.to_path_buf();
    (root.join("resource").join("resources.json").is_file()
        && root.join("config").is_dir()
        && root.join("data").is_dir())
    .then_some(root)
}

fn config_path(name: &str) -> Option<PathBuf> {
    if let Some(root) = portable_root() {
        return Some(if name == "updates" {
            root.join("data").join("updates")
        } else {
            root.join("config").join(name)
        });
    }
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA"))?;
    Some(PathBuf::from(base).join("MaaXXL").join(name))
}

fn load_auto_detect() -> bool {
    let Some(file) = config_path("auto-detect.txt") else {
        return false;
    };
    match std::fs::read_to_string(file) {
        Ok(value) => value.trim() == "on",
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

fn save_auto_detect(enabled: bool) -> std::io::Result<()> {
    save_config("auto-detect.txt", if enabled { "on" } else { "off" })
}

fn save_wallpaper_config(path: &str) -> std::io::Result<()> {
    save_config("wallpaper.txt", path)
}

fn parse_ui_transparency(text: &str) -> Option<u8> {
    let value: u8 = text.trim().parse().ok()?;
    OPACITY_LEVELS.contains(&value).then_some(value)
}

fn load_ui_transparency() -> u8 {
    config_path("ui-transparency.txt")
        .and_then(|file| std::fs::read_to_string(file).ok())
        .as_deref()
        .and_then(parse_ui_transparency)
        .unwrap_or(DEFAULT_UI_TRANSPARENCY)
}

fn save_ui_transparency(level: u8) -> std::io::Result<()> {
    save_config("ui-transparency.txt", &level.to_string())
}

fn save_config(name: &str, path: &str) -> std::io::Result<()> {
    use std::{
        fs,
        io::{Error, ErrorKind, Write},
    };
    let file = config_path(name).ok_or_else(|| Error::other("找不到配置目录"))?;
    if path.is_empty() {
        return match fs::remove_file(file) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            result => result,
        };
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    // Only replace an existing preference after a complete write.
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&temp)?;
    let result = out.write_all(path.as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    let result = result.and_then(|_| fs::rename(&temp, file));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

unsafe fn load_wallpaper_bitmap(path: &str) -> Option<Wallpaper> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut raw: *mut windows_sys::Win32::Graphics::GdiPlus::GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromFile(wide.as_ptr(), &mut raw) != 0 || raw.is_null() {
        return None;
    }
    let image = raw as *mut windows_sys::Win32::Graphics::GdiPlus::GpImage;
    let mut width = 0u32;
    let mut height = 0u32;
    let _ = GdipGetImageWidth(image, &mut width);
    let _ = GdipGetImageHeight(image, &mut height);
    if width == 0 || height == 0 {
        GdipDisposeImage(image);
        return None;
    }
    Some(Wallpaper {
        bitmap: image,
        width,
        height,
    })
}

unsafe fn gfx(hdc: HDC) -> *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics {
    let mut g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(hdc, &mut g) != 0 {
        return ptr::null_mut();
    }
    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    let _ = GdipSetCompositingQuality(g, CompositingQualityHighQuality);
    let s = ui_scale();
    let _ = GdipSetPageUnit(g, UnitPixel);
    if (s - 1.0).abs() > 0.001 {
        // All drawing code speaks 96-DPI logical pixels; scale the world
        // transform so GDI+ paths, pens and antialiasing render at native DPI.
        let _ = GdipScaleWorldTransform(g, s, s, MatrixOrderPrepend);
    }
    g
}

fn gp_argb(color: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24)
        | ((color & 0xFF) << 16)
        | (((color >> 8) & 0xFF) << 8)
        | ((color >> 16) & 0xFF)
}

unsafe fn gp_fill_path(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath,
    color: u32,
    alpha: u8,
) {
    let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill = ptr::null_mut();
    if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) != 0 {
        return;
    }
    let _ = GdipFillPath(g, brush.cast(), path);
    GdipDeleteBrush(brush.cast());
}

unsafe fn gp_stroke_path(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath,
    color: u32,
    alpha: u8,
    width: f32,
) {
    let mut pen: *mut windows_sys::Win32::Graphics::GdiPlus::GpPen = ptr::null_mut();
    if GdipCreatePen1(gp_argb(color, alpha), width.max(1.0), UnitPixel, &mut pen) != 0 {
        return;
    }
    let _ = GdipSetPenStartCap(pen, LineCapRound);
    let _ = GdipSetPenEndCap(pen, LineCapRound);
    let _ = GdipSetPenLineJoin(pen, LineJoinRound);
    let _ = GdipDrawPath(g, pen, path);
    GdipDeletePen(pen);
}

unsafe fn gp_round_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) -> *mut windows_sys::Win32::Graphics::GdiPlus::GpPath {
    let mut path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath = ptr::null_mut();
    if w <= 0.0 || h <= 0.0 || GdipCreatePath(FillModeWinding, &mut path) != 0 {
        return ptr::null_mut();
    }
    let r = radius.max(0.0).min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathLine(path, x + w, y, x + w, y + h);
        GdipAddPathLine(path, x + w, y + h, x, y + h);
        GdipAddPathLine(path, x, y + h, x, y);
        GdipClosePathFigure(path);
        return path;
    }
    let d = r * 2.0;
    GdipAddPathLine(path, x + r, y, x + w - r, y);
    GdipAddPathArc(path, x + w - d, y, d, d, -90.0, 90.0);
    GdipAddPathLine(path, x + w, y + r, x + w, y + h - r);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathLine(path, x + w - r, y + h, x + r, y + h);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipAddPathLine(path, x, y + h - r, x, y + r);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn gp_round_rect(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    rect: RECT,
    radius: f32,
    fill: Option<(u32, u8)>,
    border: Option<(u32, u8, f32)>,
) {
    if g.is_null() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let w = (rect.right - rect.left) as f32;
    let h = (rect.bottom - rect.top) as f32;
    if let Some((color, alpha)) = fill {
        let path = gp_round_path(rect.left as f32, rect.top as f32, w, h, radius);
        if !path.is_null() {
            gp_fill_path(g, path, color, alpha);
            GdipDeletePath(path);
        }
    }
    if let Some((color, alpha, width)) = border {
        let inset = width / 2.0;
        let path = gp_round_path(
            rect.left as f32 + inset,
            rect.top as f32 + inset,
            w - width,
            h - width,
            (radius - inset).max(0.0),
        );
        if !path.is_null() {
            gp_stroke_path(g, path, color, alpha, width);
            GdipDeletePath(path);
        }
    }
}

unsafe fn gp_ellipse(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    rect: RECT,
    fill: Option<(u32, u8)>,
    border: Option<(u32, u8, f32)>,
) {
    if g.is_null() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let w = (rect.right - rect.left) as f32;
    let h = (rect.bottom - rect.top) as f32;
    if let Some((color, alpha)) = fill {
        let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) == 0 {
            let _ = GdipFillEllipse(g, brush.cast(), rect.left as f32, rect.top as f32, w, h);
            GdipDeleteBrush(brush.cast());
        }
    }
    if let Some((color, alpha, width)) = border {
        let mut pen: *mut windows_sys::Win32::Graphics::GdiPlus::GpPen = ptr::null_mut();
        if GdipCreatePen1(gp_argb(color, alpha), width.max(1.0), UnitPixel, &mut pen) == 0 {
            let half = width / 2.0;
            let _ = GdipDrawArc(
                g,
                pen,
                rect.left as f32 + half,
                rect.top as f32 + half,
                (w - width).max(0.0),
                (h - width).max(0.0),
                0.0,
                360.0,
            );
            GdipDeletePen(pen);
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn gp_line(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: u32,
    alpha: u8,
    width: f32,
) {
    if g.is_null() {
        return;
    }
    let mut path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath = ptr::null_mut();
    if GdipCreatePath(FillModeWinding, &mut path) != 0 {
        return;
    }
    GdipAddPathLine(path, x1, y1, x2, y2);
    gp_stroke_path(g, path, color, alpha, width);
    GdipDeletePath(path);
}

unsafe fn gp_polyline(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    points: &[(f32, f32)],
    color: u32,
    alpha: u8,
    width: f32,
) {
    if g.is_null() || points.len() < 2 {
        return;
    }
    let mut path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath = ptr::null_mut();
    if GdipCreatePath(FillModeWinding, &mut path) != 0 {
        return;
    }
    for pair in points.windows(2) {
        GdipAddPathLine(path, pair[0].0, pair[0].1, pair[1].0, pair[1].1);
    }
    gp_stroke_path(g, path, color, alpha, width);
    GdipDeletePath(path);
}

unsafe fn gp_polygon(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    points: &[(f32, f32)],
    color: u32,
    alpha: u8,
) {
    if g.is_null() || points.len() < 3 {
        return;
    }
    let mut path: *mut windows_sys::Win32::Graphics::GdiPlus::GpPath = ptr::null_mut();
    if GdipCreatePath(FillModeWinding, &mut path) != 0 {
        return;
    }
    let last = points.len() - 1;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % (last + 1)];
        GdipAddPathLine(path, a.0, a.1, b.0, b.1);
    }
    GdipClosePathFigure(path);
    gp_fill_path(g, path, color, alpha);
    GdipDeletePath(path);
}

unsafe fn gp_check(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    x: f32,
    y: f32,
    size: f32,
    color: u32,
    width: f32,
) {
    let pts = [
        (x + size * 0.02, y + size * 0.52),
        (x + size * 0.36, y + size * 0.86),
        (x + size * 0.98, y + size * 0.14),
    ];
    gp_polyline(g, &pts, color, 255, width);
}

unsafe fn gp_trash(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    x: i32,
    y: i32,
    color: u32,
) {
    if g.is_null() {
        return;
    }
    let xf = x as f32;
    let yf = y as f32;
    gp_line(g, xf, yf + 3.5, xf + 12.0, yf + 3.5, color, 255, 1.3);
    gp_polyline(
        g,
        &[
            (xf + 4.2, yf + 3.5),
            (xf + 4.7, yf + 1.2),
            (xf + 7.3, yf + 1.2),
            (xf + 7.8, yf + 3.5),
        ],
        color,
        255,
        1.3,
    );
    gp_round_rect(
        g,
        RECT {
            left: x + 2,
            top: y + 3,
            right: x + 10,
            bottom: y + 13,
        },
        1.6,
        None,
        Some((color, 255, 1.3)),
    );
    gp_line(g, xf + 5.0, yf + 5.8, xf + 5.0, yf + 10.4, color, 255, 1.2);
    gp_line(g, xf + 7.0, yf + 5.8, xf + 7.0, yf + 10.4, color, 255, 1.2);
}

unsafe fn gp_arc(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    bounds: (f32, f32, f32, f32),
    start: f32,
    sweep: f32,
    color: u32,
    alpha: u8,
    width: f32,
) {
    let (x, y, w, h) = bounds;
    if g.is_null() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut pen: *mut windows_sys::Win32::Graphics::GdiPlus::GpPen = ptr::null_mut();
    if GdipCreatePen1(gp_argb(color, alpha), width.max(1.0), UnitPixel, &mut pen) != 0 {
        return;
    }
    let _ = GdipSetPenStartCap(pen, LineCapRound);
    let _ = GdipSetPenEndCap(pen, LineCapRound);
    let _ = GdipDrawArc(g, pen, x, y, w, h, start, sweep);
    GdipDeletePen(pen);
}

/// Small downward/upward chevron used by every drop-down face.
unsafe fn gp_chevron(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    x: f32,
    y: f32,
    color: u32,
    alpha: u8,
    open: bool,
    width: f32,
) {
    let dy = if open { -2.2 } else { 2.6 };
    gp_polyline(
        g,
        &[(x - 4.5, y - dy), (x, y + dy), (x + 4.5, y - dy)],
        color,
        alpha,
        width,
    );
}

/// Line icons drawn from primitives: no bitmap assets or external icon fonts
/// are required, and every glyph stays crisp at any DPI.
/// Kinds: 0 checklist, 1 bolt, 2 sliders, 3 gear, 4 plug, 5 image, 6 refresh, 7 info.
unsafe fn gp_icon(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    kind: usize,
    x: i32,
    y: i32,
    size: i32,
    color: u32,
    width: f32,
) {
    if g.is_null() {
        return;
    }
    let alpha = 255u8;
    let s = size as f32;
    let xf = x as f32;
    let yf = y as f32;
    let cx = xf + s / 2.0;
    let cy = yf + s / 2.0;
    match kind {
        0 => {
            gp_round_rect(
                g,
                RECT {
                    left: x + 1,
                    top: y + 1,
                    right: x + size - 1,
                    bottom: y + size - 1,
                },
                3.5,
                None,
                Some((color, alpha, width)),
            );
            gp_check(g, xf + s * 0.27, yf + s * 0.32, s * 0.46, color, width);
        }
        1 => {
            gp_polygon(
                g,
                &[
                    (xf + s * 0.60, yf + 0.5),
                    (xf + s * 0.22, yf + s * 0.56),
                    (xf + s * 0.48, yf + s * 0.56),
                    (xf + s * 0.38, yf + s - 0.5),
                    (xf + s * 0.80, yf + s * 0.42),
                    (xf + s * 0.53, yf + s * 0.42),
                ],
                color,
                alpha,
            );
        }
        2 => {
            for (i, t) in [0.22f32, 0.5, 0.78].into_iter().enumerate() {
                let ly = yf + s * t;
                gp_line(g, xf + 1.5, ly, xf + s - 1.5, ly, color, alpha, width);
                let kx = xf + s * [0.38f32, 0.64, 0.42][i];
                let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill =
                    ptr::null_mut();
                if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) == 0 {
                    let r = s * 0.115;
                    let _ = GdipFillEllipse(g, brush.cast(), kx - r, ly - r, r * 2.0, r * 2.0);
                    GdipDeleteBrush(brush.cast());
                }
            }
        }
        3 => {
            let r = s * 0.30;
            gp_ellipse(
                g,
                RECT {
                    left: (cx - r) as i32,
                    top: (cy - r) as i32,
                    right: (cx + r) as i32,
                    bottom: (cy + r) as i32,
                },
                None,
                Some((color, alpha, width)),
            );
            let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill =
                ptr::null_mut();
            if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) == 0 {
                let r2 = s * 0.085;
                let _ = GdipFillEllipse(g, brush.cast(), cx - r2, cy - r2, r2 * 2.0, r2 * 2.0);
                GdipDeleteBrush(brush.cast());
            }
            for i in 0..8 {
                let ang = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = ang.sin_cos();
                gp_line(
                    g,
                    cx + cos * s * 0.36,
                    cy + sin * s * 0.36,
                    cx + cos * s * 0.47,
                    cy + sin * s * 0.47,
                    color,
                    alpha,
                    width,
                );
            }
        }
        4 => {
            gp_round_rect(
                g,
                RECT {
                    left: x + (s * 0.26) as i32,
                    top: y + (s * 0.40) as i32,
                    right: x + (s * 0.74) as i32,
                    bottom: y + (s * 0.76) as i32,
                },
                2.5,
                None,
                Some((color, alpha, width)),
            );
            gp_line(
                g,
                xf + s * 0.38,
                yf + s * 0.12,
                xf + s * 0.38,
                yf + s * 0.40,
                color,
                alpha,
                width,
            );
            gp_line(
                g,
                xf + s * 0.62,
                yf + s * 0.12,
                xf + s * 0.62,
                yf + s * 0.40,
                color,
                alpha,
                width,
            );
            gp_line(g, cx, yf + s * 0.76, cx, yf + s * 0.92, color, alpha, width);
        }
        5 => {
            gp_round_rect(
                g,
                RECT {
                    left: x + 1,
                    top: y + 2,
                    right: x + size - 1,
                    bottom: y + size - 2,
                },
                3.0,
                None,
                Some((color, alpha, width)),
            );
            let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill =
                ptr::null_mut();
            if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) == 0 {
                let r = s * 0.085;
                let _ = GdipFillEllipse(
                    g,
                    brush.cast(),
                    xf + s * 0.28 - r,
                    yf + s * 0.28 - r,
                    r * 2.0,
                    r * 2.0,
                );
                GdipDeleteBrush(brush.cast());
            }
            gp_polyline(
                g,
                &[
                    (xf + s * 0.10, yf + s * 0.78),
                    (xf + s * 0.42, yf + s * 0.46),
                    (xf + s * 0.60, yf + s * 0.64),
                    (xf + s * 0.78, yf + s * 0.44),
                    (xf + s * 0.92, yf + s * 0.62),
                ],
                color,
                alpha,
                width,
            );
        }
        6 => {
            let r = s * 0.36;
            gp_arc(
                g,
                (cx - r, cy - r, r * 2.0, r * 2.0),
                35.0,
                290.0,
                color,
                alpha,
                width,
            );
            // Arrow head at the open end of the arc (lower right when sweeping clockwise).
            let ang = 35.0f32.to_radians();
            let (sin, cos) = ang.sin_cos();
            let ax = cx + cos * r;
            let ay = cy + sin * r;
            gp_polyline(
                g,
                &[
                    (ax - s * 0.26, ay - s * 0.08),
                    (ax, ay),
                    (ax - s * 0.10, ay - s * 0.26),
                ],
                color,
                alpha,
                width,
            );
        }
        _ => {
            gp_ellipse(
                g,
                RECT {
                    left: x + 1,
                    top: y + 1,
                    right: x + size - 1,
                    bottom: y + size - 1,
                },
                None,
                Some((color, alpha, width)),
            );
            let mut brush: *mut windows_sys::Win32::Graphics::GdiPlus::GpSolidFill =
                ptr::null_mut();
            if GdipCreateSolidFill(gp_argb(color, alpha), &mut brush) == 0 {
                let r = s * 0.075;
                let _ =
                    GdipFillEllipse(g, brush.cast(), cx - r, yf + s * 0.24 - r, r * 2.0, r * 2.0);
                GdipDeleteBrush(brush.cast());
            }
            gp_line(g, cx, yf + s * 0.44, cx, yf + s * 0.74, color, alpha, width);
        }
    }
}

/// Layered drop shadow beneath rounded surfaces. Large, faint layers first so
/// the falloff reads as a soft penumbra rather than a hard outline.
unsafe fn gp_shadow(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    rect: RECT,
    radius: f32,
    strength: u8,
) {
    if g.is_null() {
        return;
    }
    for (expand, dy, a) in [(5, 5, 4u8), (4, 4, 6), (3, 3, 8), (2, 2, 10), (1, 1, 12)] {
        let alpha = ((a as u32 * strength as u32) / 24).min(255) as u8;
        let layer = RECT {
            left: rect.left - expand,
            top: rect.top - expand + dy,
            right: rect.right + expand,
            bottom: rect.bottom + expand + dy,
        };
        // Stroke only the penumbra fringe; filling whole card-sized layers is
        // hidden by the opaque card anyway and costs a large alpha blend.
        gp_round_rect(
            g,
            layer,
            radius + expand as f32,
            None,
            Some((SHADOW, alpha, 2.4)),
        );
    }
}

/// Soft atmospheric glow: stacked, very low alpha ellipses approximate a
/// radial gradient without an extra bitmap.
unsafe fn gp_glow(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: u32,
    strength: u8,
) {
    if g.is_null() {
        return;
    }
    let steps = 12;
    for i in (0..steps).rev() {
        let t = (i as f32 + 1.0) / steps as f32;
        let w = rx * (0.25 + 0.75 * t);
        let h = ry * (0.25 + 0.75 * t);
        let falloff = 1.0 - t * 0.72;
        let alpha = ((strength as f32 * falloff) / steps as f32 * 3.4).clamp(1.0, 255.0) as u8;
        gp_round_rect(
            g,
            RECT {
                left: (cx - w) as i32,
                top: (cy - h) as i32,
                right: (cx + w) as i32,
                bottom: (cy + h) as i32,
            },
            h.min(w),
            Some((color, alpha.max(1))),
            None,
        );
    }
}

unsafe fn gp_card(
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
    rect: RECT,
    glass: Glass,
) {
    if g.is_null() {
        return;
    }
    gp_shadow(g, rect, 16.0, 22);
    gp_round_rect(
        g,
        rect,
        16.0,
        Some((CARD, glass.card)),
        Some((HAIRLINE, glass.border, 1.0)),
    );
}

unsafe fn fill_rect_r(hdc: HDC, rect: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        let _ = FillRect(hdc, &rect_scaled(rect), brush);
        DeleteObject(brush);
    }
}

unsafe fn draw_text(hdc: HDC, text: &str, mut rect: RECT, color: u32, font: HFONT, flags: u32) {
    if text.is_empty() {
        return;
    }
    rect = rect_scaled(rect);
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    buf.push(0);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(
        hdc,
        readable(color, UI_TRANSPARENCY.load(Ordering::Relaxed)),
    );
    let old = SelectObject(hdc, font);
    DrawTextW(
        hdc,
        buf.as_mut_ptr(),
        (buf.len() - 1) as i32,
        &mut rect,
        flags | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
}

unsafe fn text_width(hdc: HDC, text: &str, font: HFONT) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    buf.push(0);
    let old = SelectObject(hdc, font);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        hdc,
        buf.as_mut_ptr(),
        (buf.len() - 1) as i32,
        &mut rect,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
    let s = ui_scale();
    (((rect.right - rect.left).max(0) as f32) / s).round() as i32
}

unsafe fn list_item_text(ds: &DRAWITEMSTRUCT) -> String {
    let (length, text) = if matches!(
        ds.CtlID as usize,
        PORT | INSTANCE | ADD_TASK | APPLICATION | ROLE | DONE_LABEL
    ) {
        (CB_GETLBTEXTLEN, CB_GETLBTEXT)
    } else {
        (LB_GETTEXTLEN, LB_GETTEXT)
    };
    let len = SendMessageW(ds.hwndItem, length, ds.itemID as usize, 0);
    if len < 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    SendMessageW(
        ds.hwndItem,
        text,
        ds.itemID as usize,
        buf.as_mut_ptr() as isize,
    );
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

// Keep the real edit, drop list and button hit testing. Only the area around
// the edit belongs to us: one border is already painted by the parent.
unsafe fn paint_port_button(hwnd: HWND, dc: HDC, info: &COMBOBOXINFO) {
    let mut rc = mem::zeroed::<RECT>();
    GetClientRect(hwnd, &mut rc);
    let saved = SaveDC(dc);
    let edit = info.rcItem;
    ExcludeClipRect(dc, edit.left, edit.top, edit.right, edit.bottom);
    FillRect(dc, &rc, cached_brush(INNER_BG) as HBRUSH);
    let gp = gfx(dc);
    if !gp.is_null() {
        let open = SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0;
        let color = if IsWindowEnabled(hwnd) == 0 {
            DISABLED_TEXT
        } else if open || GetFocus() == info.hwndItem {
            ACCENT
        } else if hover_id() == PORT {
            ACCENT_DEEP
        } else {
            INK_2
        };
        let btn = info.rcButton;
        let x = (btn.left + btn.right) as f32 / (2.0 * ui_scale());
        let y = rc.bottom as f32 / (2.0 * ui_scale());
        gp_chevron(gp, x, y, color, 255, open, 1.9);
        GdipDeleteGraphics(gp);
    }
    RestoreDC(dc, saved);
}

// The closed face of a drop-down list is drawn as one rounded field with the
// current selection and a chevron. The native popup list and its keyboard and
// accessibility behaviour stay untouched.
unsafe fn paint_combo_face(hwnd: HWND, dc: HDC, _: &COMBOBOXINFO) {
    let Some(app) = (GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *const App).as_ref()
    else {
        return;
    };
    app.paint_child_scene(dc, hwnd);
    let mut rc = mem::zeroed::<RECT>();
    GetClientRect(hwnd, &mut rc);
    let rect = rect_logical(rc);
    let id = GetDlgCtrlID(hwnd) as usize;
    let enabled = IsWindowEnabled(hwnd) != 0;
    let open = SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0;
    let focused = GetFocus() == hwnd;
    let hovered = hover_id() == id;
    let border = if !enabled {
        (HAIRLINE, 255, 1.0)
    } else if open || focused {
        (ACCENT, 255, 1.5)
    } else if hovered {
        (PORT_BORDER, 255, 1.2)
    } else {
        (HAIRLINE, 255, 1.0)
    };
    let fill = INNER_BG;
    let gp = gfx(dc);
    if !gp.is_null() {
        gp_round_rect(gp, rect, 10.0, Some((fill, 255)), Some(border));
        let chevron = if !enabled {
            DISABLED_TEXT
        } else if open || focused {
            ACCENT
        } else if hovered {
            ACCENT_DEEP
        } else {
            INK_2
        };
        gp_chevron(
            gp,
            (rect.right - 16) as f32,
            (rect.top + rect.bottom) as f32 / 2.0,
            chevron,
            255,
            open,
            1.9,
        );
        GdipDeleteGraphics(gp);
    }
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    let text = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
    let selected = SendMessageW(hwnd, CB_GETCURSEL, 0, 0);
    let placeholder = matches!(id, INSTANCE | APPLICATION) && selected <= 0;
    let color = if !enabled {
        DISABLED_TEXT
    } else if placeholder {
        MUTED
    } else if matches!(id, ROLE | DONE_LABEL) {
        INK_2
    } else {
        INK
    };
    draw_text(
        dc,
        &text,
        RECT {
            left: rect.left + 12,
            top: rect.top,
            right: rect.right - 28,
            bottom: rect.bottom,
        },
        color,
        app.fonts().regular,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

unsafe extern "system" fn combo_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) && track_hover(hwnd, msg) {
        let _ = InvalidateRect(hwnd, ptr::null(), 0);
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        let _ = InvalidateRect(hwnd, ptr::null(), 0);
    }
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
        let mut info = mem::zeroed::<COMBOBOXINFO>();
        info.cbSize = mem::size_of::<COMBOBOXINFO>() as u32;
        if GetComboBoxInfo(hwnd, &mut info) != 0 {
            let id = GetDlgCtrlID(hwnd) as usize;
            let paint: unsafe fn(HWND, HDC, &COMBOBOXINFO) = if id == ADD_TASK {
                daily_list::paint_add_task
            } else if id == PORT {
                paint_port_button
            } else {
                paint_combo_face
            };
            if msg == WM_PAINT && wp == 0 {
                let mut ps = mem::zeroed::<PAINTSTRUCT>();
                let dc = BeginPaint(hwnd, &mut ps);
                paint(hwnd, dc, &info);
                EndPaint(hwnd, &ps);
            } else {
                paint(hwnd, wp as HDC, &info);
            }
            return 0;
        }
    }
    widget_default(hwnd, msg, wp, lp)
}

unsafe extern "system" fn button_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) && track_hover(hwnd, msg) {
        InvalidateRect(hwnd, ptr::null(), 0);
    }
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_KEYDOWN) {
        let id = GetDlgCtrlID(hwnd) as usize;
        let view = if msg == WM_KEYDOWN {
            wp == VK_RETURN as usize
        } else {
            lp as i16 as i32 >= sp(TASK_CHECK_WIDTH)
        };
        if view && task_index(id).is_some() && IsWindowVisible(hwnd) != 0 {
            if IsWindowEnabled(hwnd) != 0 {
                SetFocus(hwnd);
            }
            let mut point = POINT {
                x: 0,
                y: (lp >> 16) as i16 as i32,
            };
            let y = if msg == WM_KEYDOWN {
                0
            } else {
                MapWindowPoints(hwnd, GetParent(hwnd), &mut point, 1);
                point.y as LPARAM
            };
            SendMessageW(GetParent(hwnd), WM_VIEW_TASK, id, y);
            return 0;
        }
    }
    if msg == BM_GETCHECK {
        let id = GetDlgCtrlID(hwnd) as usize;
        return if check_state(id) {
            BST_CHECKED as LRESULT
        } else {
            BST_UNCHECKED as LRESULT
        };
    }
    if msg == BM_SETCHECK {
        if IsWindowEnabled(hwnd) == 0 {
            return 0;
        }
        let id = GetDlgCtrlID(hwnd) as usize;
        set_check_state(id, wp == BST_CHECKED as WPARAM);
        let _ = InvalidateRect(hwnd, ptr::null(), 1);
        let parent = GetParent(hwnd);
        if !parent.is_null() {
            let _ = InvalidateRect(parent, ptr::null(), 0);
        }
        return 0;
    }
    widget_default(hwnd, msg, wp, lp)
}

unsafe fn widget_default(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old = OLD_PROCS
        .with(|m| m.borrow().get(&(hwnd as isize)).copied())
        .unwrap_or(0);
    if old != 0 {
        let prev: WNDPROC = Some(mem::transmute::<
            isize,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        >(old));
        CallWindowProcW(prev, hwnd, msg, wp, lp)
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparency_levels_map_to_expected_glass_alphas() {
        let opaque = glass(0);
        assert_eq!(
            (
                opaque.veil,
                opaque.bar,
                opaque.card,
                opaque.border,
                opaque.option,
                opaque.soft,
            ),
            (255, 255, 255, 255, 255, 255)
        );
        let light = glass(25);
        assert_eq!(
            (
                light.veil,
                light.bar,
                light.card,
                light.border,
                light.option,
                light.soft,
            ),
            (208, 240, 150, 235, 110, 180)
        );
        let medium = glass(50);
        assert_eq!(
            (
                medium.veil,
                medium.bar,
                medium.card,
                medium.border,
                medium.option,
                medium.soft,
            ),
            (165, 215, 105, 200, 70, 150)
        );
        let high = glass(75);
        assert_eq!(
            (
                high.veil,
                high.bar,
                high.card,
                high.border,
                high.option,
                high.soft,
            ),
            (125, 185, 75, 170, 50, 115)
        );
        assert_eq!(glass(100).veil, 125);
    }

    #[test]
    fn transparency_config_only_accepts_four_levels() {
        assert_eq!(parse_ui_transparency("0"), Some(0));
        assert_eq!(parse_ui_transparency(" 25\n"), Some(25));
        assert_eq!(parse_ui_transparency("50"), Some(50));
        assert_eq!(parse_ui_transparency("75"), Some(75));
        for bad in ["", "100", "7", "-1", "abc", "50.0"] {
            assert_eq!(parse_ui_transparency(bad), None);
        }
    }

    #[test]
    fn opacity_labels_and_buttons_match_levels() {
        assert_eq!(opacity_name(0), "不透明");
        assert_eq!(opacity_name(25), "25%");
        assert_eq!(opacity_label(50), "UI 透明度 · 当前 50%");
        assert_eq!(opacity_from_control(OPACITY_OPAQUE), Some(0));
        assert_eq!(opacity_from_control(OPACITY_LIGHT), Some(25));
        assert_eq!(opacity_from_control(OPACITY_MEDIUM), Some(50));
        assert_eq!(opacity_from_control(OPACITY_HIGH), Some(75));
        assert_eq!(opacity_from_control(OPACITY_LABEL), None);
    }

    #[test]
    fn faint_text_darkens_only_while_glass_is_transparent() {
        assert_eq!(readable(MUTED, 0), MUTED);
        assert_eq!(readable(INK_2, 0), INK_2);
        assert_eq!(readable(MUTED, 25), INK_2);
        assert_eq!(readable(MUTED, 50), INK_2);
        assert_eq!(readable(INK_2, 50), INK_2);
        assert_eq!(readable(MUTED, 75), INK);
        assert_eq!(readable(INK_2, 75), INK);
        assert_eq!(readable(INK, 75), INK);
        assert_eq!(readable(ACCENT, 75), ACCENT);
    }
}
