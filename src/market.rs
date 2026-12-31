//! 每日市集：自动领取免费商品，并按设置谨慎购买带折扣 / 金币出售的金、银酒铃。
//!
//! 识别全部基于 720×1280 基准画面（16:9 模拟器画面等比缩小）。商品位置每帧
//! 从价格条动态检测，不假设固定的滚动偏移；所有购买都先在商品格上识别徽标、
//! 图标与币种，再点击打开购买面板复核，确认无误后只购买 1 件，不点击数量加减。
//!
//! 布局与素材来源：商品格列距、价格条、徽标位置与购买面板按钮坐标已与游戏
//! v1.7.3 解包 prefab（ui_prefab_ui_store_assets_all 的 StoreProductItem /
//! UI_BuyInter）交叉核对；徽标、币种、铃铛与面板模板取自公开参考项目
//! Higanoneko/MAAXXL（MIT）的 16:9 实拍量取结果。用户提供的 20:9 手机截图
//! 是 4 列布局，本模块尚未支持：缺少该比例下购买面板与奖励弹窗的真实画面，
//! 不凭猜测扩展流程。
use crate::adb::{Adb, Device, Frame, Transport};
use crate::login;
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const PAGE_WIDTH: u32 = 720;
pub const PAGE_HEIGHT: u32 = 1280;
const MAX_SWIPES: u32 = 6;
const SWIPE_MS: u32 = 400;
const MAX_IMAGE_ACTIONS: u32 = 4;

/// 用户在界面上勾选的市集购买项。默认全部关闭，只有免费领取始终执行。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarketOptions {
    /// 打折 20% 的银酒铃（钻石 / 彩色宝石支付）。
    pub discount_silver_20: bool,
    /// 打折 50% 的银酒铃（钻石 / 彩色宝石支付）。
    pub discount_silver_50: bool,
    /// 打折 20% 的金酒铃（钻石 / 彩色宝石支付）。
    pub discount_gold_20: bool,
    /// 打折 50% 的金酒铃（钻石 / 彩色宝石支付）。
    pub discount_gold_50: bool,
    /// 金币购买的金酒铃。
    pub coin_gold: bool,
    /// 金币购买的银酒铃。
    pub coin_silver: bool,
}

/// 可购买的铃铛类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaidCategory {
    Silver20,
    Silver50,
    Gold20,
    Gold50,
    CoinSilver,
    CoinGold,
}

impl PaidCategory {
    pub fn label(self) -> &'static str {
        match self {
            PaidCategory::Silver20 => "20%OFF 银酒铃",
            PaidCategory::Silver50 => "50%OFF 银酒铃",
            PaidCategory::Gold20 => "20%OFF 金酒铃",
            PaidCategory::Gold50 => "50%OFF 金酒铃",
            PaidCategory::CoinSilver => "金币 银酒铃",
            PaidCategory::CoinGold => "金币 金酒铃",
        }
    }

    fn enabled(self, options: &MarketOptions) -> bool {
        match self {
            PaidCategory::Silver20 => options.discount_silver_20,
            PaidCategory::Silver50 => options.discount_silver_50,
            PaidCategory::Gold20 => options.discount_gold_20,
            PaidCategory::Gold50 => options.discount_gold_50,
            PaidCategory::CoinSilver => options.coin_silver,
            PaidCategory::CoinGold => options.coin_gold,
        }
    }

    fn currency(self) -> Currency {
        match self {
            PaidCategory::Silver20
            | PaidCategory::Silver50
            | PaidCategory::Gold20
            | PaidCategory::Gold50 => Currency::Diamond,
            PaidCategory::CoinSilver | PaidCategory::CoinGold => Currency::Coin,
        }
    }

    fn from_card(bell: BellKind, badge: Option<Badge>, currency: Option<Currency>) -> Option<Self> {
        match (bell, badge, currency) {
            (BellKind::Silver, Some(Badge::Off20), Some(Currency::Diamond)) => Some(Self::Silver20),
            (BellKind::Silver, Some(Badge::Off50), Some(Currency::Diamond)) => Some(Self::Silver50),
            (BellKind::Gold, Some(Badge::Off20), Some(Currency::Diamond)) => Some(Self::Gold20),
            (BellKind::Gold, Some(Badge::Off50), Some(Currency::Diamond)) => Some(Self::Gold50),
            (BellKind::Silver, None, Some(Currency::Coin)) => Some(Self::CoinSilver),
            (BellKind::Gold, None, Some(Currency::Coin)) => Some(Self::CoinGold),
            _ => None,
        }
    }
}

/// 一次市集流程的结果汇总。
#[derive(Clone, Debug, Default)]
pub struct MarketOutcome {
    pub elapsed_ms: u128,
    pub free_claimed: u32,
    pub paid_bought: u32,
    pub skipped: u32,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BellKind {
    Silver,
    Gold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Badge {
    Free,
    Off20,
    Off50,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Currency {
    Coin,
    Diamond,
    Work,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    x: u32,
    y: u32,
    w: u32,
    price_top: u32,
    row: usize,
    col: usize,
}

struct Shot {
    raw: Frame,
    img: Frame,
    raw_w: u32,
    raw_h: u32,
}

// ---------------------------------------------------------------------------
// 图像与模板
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Rgba {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

fn load_rgba(name: &str) -> Result<Rgba, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("market")
        .join(name);
    let data = std::fs::read(&path).map_err(|_| format!("缺少市集素材：{name}"))?;
    let mut decoder = png::Decoder::new(&data[..]);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|_| format!("市集素材损坏：{name}"))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4_000_000 {
        return Err(format!("市集素材尺寸异常：{name}"));
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| format!("市集素材损坏：{name}"))?;
    reader
        .finish()
        .map_err(|_| format!("市集素材损坏：{name}"))?;
    let samples = frame.color_type.samples();
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for chunk in buf[..frame.buffer_size()].chunks_exact(samples) {
        match chunk {
            [v] => px.extend_from_slice(&[*v, *v, *v, 255]),
            [v, a] => px.extend_from_slice(&[*v, *v, *v, *a]),
            [r, g, b] => px.extend_from_slice(&[*r, *g, *b, 255]),
            [r, g, b, a] => px.extend_from_slice(&[*r, *g, *b, *a]),
            _ => return Err(format!("市集素材格式不支持：{name}")),
        }
    }
    Ok(Rgba { w, h, px })
}

fn resize_rgba_area(src: &Rgba, dw: u32, dh: u32) -> Rgba {
    let sx = src.w as f64 / dw as f64;
    let sy = src.h as f64 / dh as f64;
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = dy as f64 * sy;
        let y1 = ((dy + 1) as f64 * sy).min(src.h as f64);
        let iy0 = y0.floor() as u32;
        let iy1 = (y1.ceil() as u32).min(src.h);
        for dx in 0..dw {
            let x0 = dx as f64 * sx;
            let x1 = ((dx + 1) as f64 * sx).min(src.w as f64);
            let ix0 = x0.floor() as u32;
            let ix1 = (x1.ceil() as u32).min(src.w);
            let mut acc = [0.0f64; 4];
            let mut wsum = 0.0f64;
            for y in iy0..iy1 {
                let wy = (y as f64 + 1.0).min(y1) - (y as f64).max(y0);
                if wy <= 0.0 {
                    continue;
                }
                for x in ix0..ix1 {
                    let wx = (x as f64 + 1.0).min(x1) - (x as f64).max(x0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let wgt = wx * wy;
                    let p = ((y * src.w + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src.px[p + c] as f64 * wgt;
                    }
                    wsum += wgt;
                }
            }
            let o = ((dy * dw + dx) * 4) as usize;
            if wsum > 0.0 {
                for c in 0..4 {
                    out[o + c] = (acc[c] / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Rgba {
        w: dw,
        h: dh,
        px: out,
    }
}

fn resize_rgba_bilinear(src: &Rgba, dw: u32, dh: u32) -> Rgba {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let fy = ((dy as f64 + 0.5) * src.h as f64 / dh as f64 - 0.5).max(0.0);
        let y0 = (fy.floor() as u32).min(src.h - 1);
        let y1 = (y0 + 1).min(src.h - 1);
        let wy = fy - y0 as f64;
        for dx in 0..dw {
            let fx = ((dx as f64 + 0.5) * src.w as f64 / dw as f64 - 0.5).max(0.0);
            let x0 = (fx.floor() as u32).min(src.w - 1);
            let x1 = (x0 + 1).min(src.w - 1);
            let wx = fx - x0 as f64;
            let o = ((dy * dw + dx) * 4) as usize;
            for c in 0..4usize {
                let p00 = src.px[((y0 * src.w + x0) * 4 + c as u32) as usize] as f64;
                let p01 = src.px[((y0 * src.w + x1) * 4 + c as u32) as usize] as f64;
                let p10 = src.px[((y1 * src.w + x0) * 4 + c as u32) as usize] as f64;
                let p11 = src.px[((y1 * src.w + x1) * 4 + c as u32) as usize] as f64;
                let top = p00 + (p01 - p00) * wx;
                let bot = p10 + (p11 - p10) * wx;
                out[o + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Rgba {
        w: dw,
        h: dh,
        px: out,
    }
}

/// 去掉透明像素影响的 RGB 模板（透明部分按黑底合成，与参考实现的徽标判据一致）。
#[derive(Clone)]
struct RgbTpl {
    w: u32,
    h: u32,
    rgb: Vec<f32>,
    sum_t: f64,
    var_t: f64,
    count: f64,
}

impl RgbTpl {
    fn from_rgba(img: &Rgba) -> Self {
        let mut rgb = Vec::with_capacity((img.w * img.h * 3) as usize);
        for px in img.px.as_chunks::<4>().0 {
            let a = px[3] as f64 / 255.0;
            for &v in &px[..3] {
                rgb.push((v as f64 * a) as f32);
            }
        }
        let mut sum = 0.0f64;
        let mut sum2 = 0.0f64;
        for v in &rgb {
            let v = *v as f64;
            sum += v;
            sum2 += v * v;
        }
        let count = rgb.len() as f64;
        RgbTpl {
            w: img.w,
            h: img.h,
            rgb,
            sum_t: sum,
            var_t: (sum2 - sum * sum / count).max(1e-9),
            count,
        }
    }
}

#[derive(Clone)]
struct SimpleTpl {
    w: u32,
    h: u32,
    vals: Vec<f32>,
    energy: f64,
}

impl SimpleTpl {
    fn from_rgba(img: &Rgba) -> Self {
        let mut vals = Vec::with_capacity((img.w * img.h * 3) as usize);
        let mut energy = 0.0f64;
        for px in img.px.as_chunks::<4>().0 {
            let a = px[3] as f64 / 255.0;
            for &c in &px[..3] {
                let v = c as f64 * a;
                vals.push(v as f32);
                energy += v * v;
            }
        }
        SimpleTpl {
            w: img.w,
            h: img.h,
            vals,
            energy: energy.max(1e-9),
        }
    }
}

#[derive(Clone)]
struct MaskTpl {
    w: u32,
    h: u32,
    xs: Vec<u16>,
    ys: Vec<u16>,
    rgb: Vec<f32>,
    sum_t: f64,
    var_t: f64,
    count: f64,
}

impl MaskTpl {
    fn from_resized(img: &Rgba, stride: usize) -> Option<Self> {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut all_rgb = Vec::new();
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for y in 0..img.h {
            for x in 0..img.w {
                let p = ((y * img.w + x) * 4) as usize;
                if img.px[p + 3] > 240 {
                    xs.push(x);
                    ys.push(y);
                    all_rgb.push([img.px[p] as f32, img.px[p + 1] as f32, img.px[p + 2] as f32]);
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if xs.is_empty() {
            return None;
        }
        let mut out_x = Vec::new();
        let mut out_y = Vec::new();
        let mut out_rgb = Vec::new();
        let mut sum = 0.0f64;
        let mut sum2 = 0.0f64;
        for i in (0..xs.len()).step_by(stride.max(1)) {
            out_x.push((xs[i] - min_x) as u16);
            out_y.push((ys[i] - min_y) as u16);
            for v in all_rgb[i] {
                let v = v as f64;
                out_rgb.push(v as f32);
                sum += v;
                sum2 += v * v;
            }
        }
        let count = out_rgb.len() as f64;
        if count < 3.0 {
            return None;
        }
        Some(MaskTpl {
            w: max_x - min_x + 1,
            h: max_y - min_y + 1,
            xs: out_x,
            ys: out_y,
            rgb: out_rgb,
            sum_t: sum,
            var_t: (sum2 - sum * sum / count).max(1e-9),
            count,
        })
    }
}

struct BellVariant {
    full: MaskTpl,
    coarse: MaskTpl,
}

struct BellSet {
    variants: Vec<BellVariant>,
}

const ART_SIZES: [u32; 7] = [72, 74, 76, 77, 78, 80, 82];

fn build_bell_set(src: &Rgba) -> BellSet {
    let mut variants = Vec::new();
    for size in ART_SIZES {
        let resized = resize_rgba_area(src, size, size);
        if let (Some(full), Some(coarse)) = (
            MaskTpl::from_resized(&resized, 1),
            MaskTpl::from_resized(&resized, 5),
        ) {
            variants.push(BellVariant { full, coarse });
        }
    }
    BellSet { variants }
}

struct Templates {
    bag: RgbTpl,
    daily_tab: RgbTpl,
    badge_free: RgbTpl,
    badge_20: RgbTpl,
    badge_50: RgbTpl,
    currency_coin: SimpleTpl,
    currency_diamond: SimpleTpl,
    currency_work: SimpleTpl,
    panel_coin: SimpleTpl,
    panel_diamond: SimpleTpl,
    panel_work: SimpleTpl,
    price_free: RgbTpl,
    nav_back: RgbTpl,
    nav_cancel: RgbTpl,
    nav_panel: RgbTpl,
    nav_quantity: RgbTpl,
    quantity_active: RgbTpl,
    buy_left: RgbTpl,
    buy_right: RgbTpl,
    silver: BellSet,
    gold: BellSet,
}

fn rgb_template(t: &Rgba) -> RgbTpl {
    RgbTpl::from_rgba(t)
}

fn load_templates() -> Result<Templates, String> {
    let coin = load_rgba("currency_coin.png")?;
    let diamond = load_rgba("currency_diamond.png")?;
    let work = load_rgba("currency_work.png")?;
    let coin22 = resize_rgba_bilinear(&coin, 22, 22);
    let diamond22 = resize_rgba_bilinear(&diamond, 22, 22);
    let work22 = resize_rgba_bilinear(&work, 22, 22);
    Ok(Templates {
        bag: rgb_template(&load_rgba("market_bag.png")?),
        daily_tab: rgb_template(&load_rgba("market_daily_tab.png")?),
        badge_free: rgb_template(&load_rgba("badge_free.png")?),
        badge_20: rgb_template(&load_rgba("badge_20off.png")?),
        badge_50: rgb_template(&load_rgba("badge_50off.png")?),
        currency_coin: SimpleTpl::from_rgba(&coin),
        currency_diamond: SimpleTpl::from_rgba(&diamond),
        currency_work: SimpleTpl::from_rgba(&work),
        panel_coin: SimpleTpl::from_rgba(&coin22),
        panel_diamond: SimpleTpl::from_rgba(&diamond22),
        panel_work: SimpleTpl::from_rgba(&work22),
        price_free: rgb_template(&load_rgba("price_free.png")?),
        nav_back: rgb_template(&load_rgba("nav_back.png")?),
        nav_cancel: rgb_template(&load_rgba("nav_cancel.png")?),
        nav_panel: rgb_template(&load_rgba("nav_panel.png")?),
        nav_quantity: rgb_template(&load_rgba("nav_quantity.png")?),
        quantity_active: rgb_template(&load_rgba("quantity_active.png")?),
        buy_left: rgb_template(&load_rgba("buy_left.png")?),
        buy_right: rgb_template(&load_rgba("buy_right.png")?),
        silver: build_bell_set(&load_rgba("bell_silver.png")?),
        gold: build_bell_set(&load_rgba("bell_gold.png")?),
    })
}

fn templates() -> Result<&'static Templates, String> {
    static CACHE: OnceLock<Result<Templates, String>> = OnceLock::new();
    CACHE
        .get_or_init(load_templates)
        .as_ref()
        .map_err(Clone::clone)
}

// ---------------------------------------------------------------------------
// 缩放与坐标
// ---------------------------------------------------------------------------

fn resize_frame_area(src: &Frame, dw: u32, dh: u32) -> Frame {
    let sx = src.width as f64 / dw as f64;
    let sy = src.height as f64 / dh as f64;
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = dy as f64 * sy;
        let y1 = ((dy + 1) as f64 * sy).min(src.height as f64);
        let iy0 = y0.floor() as u32;
        let iy1 = (y1.ceil() as u32).min(src.height);
        for dx in 0..dw {
            let x0 = dx as f64 * sx;
            let x1 = ((dx + 1) as f64 * sx).min(src.width as f64);
            let ix0 = x0.floor() as u32;
            let ix1 = (x1.ceil() as u32).min(src.width);
            let mut acc = [0.0f64; 4];
            let mut wsum = 0.0f64;
            for y in iy0..iy1 {
                let wy = (y as f64 + 1.0).min(y1) - (y as f64).max(y0);
                if wy <= 0.0 {
                    continue;
                }
                for x in ix0..ix1 {
                    let wx = (x as f64 + 1.0).min(x1) - (x as f64).max(x0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let wgt = wx * wy;
                    let p = ((y * src.width + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src.bgra[p + c] as f64 * wgt;
                    }
                    wsum += wgt;
                }
            }
            let o = ((dy * dw + dx) * 4) as usize;
            if wsum > 0.0 {
                for c in 0..4 {
                    out[o + c] = (acc[c] / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Frame {
        width: dw,
        height: dh,
        bgra: out,
    }
}

fn resize_frame_bilinear(src: &Frame, dw: u32, dh: u32) -> Frame {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let fy = ((dy as f64 + 0.5) * src.height as f64 / dh as f64 - 0.5).max(0.0);
        let y0 = (fy.floor() as u32).min(src.height - 1);
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = fy - y0 as f64;
        for dx in 0..dw {
            let fx = ((dx as f64 + 0.5) * src.width as f64 / dw as f64 - 0.5).max(0.0);
            let x0 = (fx.floor() as u32).min(src.width - 1);
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = fx - x0 as f64;
            let o = ((dy * dw + dx) * 4) as usize;
            for c in 0..4usize {
                let p00 = src.bgra[((y0 * src.width + x0) * 4 + c as u32) as usize] as f64;
                let p01 = src.bgra[((y0 * src.width + x1) * 4 + c as u32) as usize] as f64;
                let p10 = src.bgra[((y1 * src.width + x0) * 4 + c as u32) as usize] as f64;
                let p11 = src.bgra[((y1 * src.width + x1) * 4 + c as u32) as usize] as f64;
                let top = p00 + (p01 - p00) * wx;
                let bot = p10 + (p11 - p10) * wx;
                out[o + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame {
        width: dw,
        height: dh,
        bgra: out,
    }
}

fn to_canvas(raw: &Frame) -> Result<Frame, String> {
    if raw.width == 0 || raw.height == 0 || raw.bgra.len() < (raw.width * raw.height * 4) as usize {
        return Err("截图尺寸异常，无法识别市集。".into());
    }
    let ratio = raw.height as f64 / raw.width as f64;
    let target = 16.0 / 9.0;
    if (ratio - target).abs() > 0.03 {
        return Err(format!(
            "当前画面为 {}×{}，市集流程仅支持 16:9 画面（如 1080×1920 或 720×1280）。",
            raw.width, raw.height
        ));
    }
    if raw.width == PAGE_WIDTH && raw.height == PAGE_HEIGHT {
        Ok(raw.clone())
    } else {
        Ok(resize_frame_area(raw, PAGE_WIDTH, PAGE_HEIGHT))
    }
}

fn capture_shot<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<Shot, String> {
    let raw = adb.capture(device)?;
    let img = to_canvas(&raw)?;
    Ok(Shot {
        raw_w: raw.width,
        raw_h: raw.height,
        raw,
        img,
    })
}

fn tap_base<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    raw_w: u32,
    raw_h: u32,
    bx: u32,
    by: u32,
) -> Result<(), String> {
    let x = ((bx as f64 * raw_w as f64) / PAGE_WIDTH as f64).round() as u32;
    let y = ((by as f64 * raw_h as f64) / PAGE_HEIGHT as f64).round() as u32;
    adb.tap(
        device,
        x.min(raw_w.saturating_sub(1)),
        y.min(raw_h.saturating_sub(1)),
    )
}

fn swipe_up<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    raw_w: u32,
    raw_h: u32,
) -> Result<(), String> {
    let x = ((360.0 * raw_w as f64) / PAGE_WIDTH as f64).round() as u32;
    let y1 = ((1000.0 * raw_h as f64) / PAGE_HEIGHT as f64).round() as u32;
    let y2 = ((640.0 * raw_h as f64) / PAGE_HEIGHT as f64).round() as u32;
    adb.swipe(device, x, y1, x, y2, SWIPE_MS)
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---------------------------------------------------------------------------
// 匹配算法
// ---------------------------------------------------------------------------

fn ncc_at(frame: &Frame, tpl: &RgbTpl, x: u32, y: u32) -> f64 {
    let mut sum_i = 0.0f64;
    let mut sum_i2 = 0.0f64;
    let mut sum_it = 0.0f64;
    let mut ti = 0usize;
    for dy in 0..tpl.h {
        let row = ((y + dy) * frame.width + x) as usize * 4;
        for dx in 0..tpl.w {
            let p = row + dx as usize * 4;
            let r = frame.bgra[p + 2] as f64;
            let g = frame.bgra[p + 1] as f64;
            let b = frame.bgra[p] as f64;
            sum_i += r + g + b;
            sum_i2 += r * r + g * g + b * b;
            sum_it +=
                r * tpl.rgb[ti] as f64 + g * tpl.rgb[ti + 1] as f64 + b * tpl.rgb[ti + 2] as f64;
            ti += 3;
        }
    }
    let cov = sum_it - sum_i * tpl.sum_t / tpl.count;
    let var_i = sum_i2 - sum_i * sum_i / tpl.count;
    if var_i <= 1e-9 {
        0.0
    } else {
        cov / (var_i * tpl.var_t).sqrt()
    }
}

/// 在 ROI 内搜索模板的最佳 NCC 匹配。`roi = [x, y, w, h]`；step > 1 时先粗扫再在最佳点附近细扫。
fn best_ncc(frame: &Frame, tpl: &RgbTpl, roi: [u32; 4], step: u32) -> Option<(f64, u32, u32)> {
    let rx = roi[0].min(frame.width);
    let ry = roi[1].min(frame.height);
    let rx1 = (roi[0].saturating_add(roi[2])).min(frame.width);
    let ry1 = (roi[1].saturating_add(roi[3])).min(frame.height);
    if rx1 <= rx || ry1 <= ry || tpl.w > rx1 - rx || tpl.h > ry1 - ry {
        return None;
    }
    let max_x = rx1 - tpl.w;
    let max_y = ry1 - tpl.h;
    let step = step.max(1);
    let mut best = (-2.0f64, rx, ry);
    let mut y = ry;
    loop {
        let mut x = rx;
        loop {
            let s = ncc_at(frame, tpl, x, y);
            if s > best.0 {
                best = (s, x, y);
            }
            if max_x - x < step {
                break;
            }
            x += step;
        }
        if max_y - y < step {
            break;
        }
        y += step;
    }
    if step > 1 {
        let r = step - 1;
        let bx = best.1 as i64;
        let by = best.2 as i64;
        for dy in -(r as i64)..=(r as i64) {
            for dx in -(r as i64)..=(r as i64) {
                let nx = (bx + dx).clamp(rx as i64, max_x as i64) as u32;
                let ny = (by + dy).clamp(ry as i64, max_y as i64) as u32;
                let s = ncc_at(frame, tpl, nx, ny);
                if s > best.0 {
                    best = (s, nx, ny);
                }
            }
        }
    }
    Some(best)
}

fn sqdiff_at(frame: &Frame, tpl: &SimpleTpl, x: u32, y: u32) -> f64 {
    let mut diff = 0.0f64;
    let mut energy_i = 0.0f64;
    let mut ti = 0usize;
    for dy in 0..tpl.h {
        let row = ((y + dy) * frame.width + x) as usize * 4;
        for dx in 0..tpl.w {
            let p = row + dx as usize * 4;
            let vals = [
                frame.bgra[p + 2] as f64,
                frame.bgra[p + 1] as f64,
                frame.bgra[p] as f64,
            ];
            for c in 0..3 {
                let t = tpl.vals[ti + c] as f64;
                let d = vals[c] - t;
                diff += d * d;
                energy_i += vals[c] * vals[c];
            }
            ti += 3;
        }
    }
    if energy_i <= 1e-9 {
        0.0
    } else {
        1.0 - diff / (energy_i * tpl.energy).sqrt()
    }
}

fn best_sqdiff(
    frame: &Frame,
    tpl: &SimpleTpl,
    roi: [u32; 4],
    step: u32,
) -> Option<(f64, u32, u32)> {
    let rx = roi[0].min(frame.width);
    let ry = roi[1].min(frame.height);
    let rx1 = (roi[0].saturating_add(roi[2])).min(frame.width);
    let ry1 = (roi[1].saturating_add(roi[3])).min(frame.height);
    if rx1 <= rx || ry1 <= ry || tpl.w > rx1 - rx || tpl.h > ry1 - ry {
        return None;
    }
    let max_x = rx1 - tpl.w;
    let max_y = ry1 - tpl.h;
    let step = step.max(1);
    let mut best = (-2.0f64, rx, ry);
    let mut y = ry;
    loop {
        let mut x = rx;
        loop {
            let s = sqdiff_at(frame, tpl, x, y);
            if s > best.0 {
                best = (s, x, y);
            }
            if max_x - x < step {
                break;
            }
            x += step;
        }
        if max_y - y < step {
            break;
        }
        y += step;
    }
    if step > 1 {
        let r = step - 1;
        let bx = best.1 as i64;
        let by = best.2 as i64;
        for dy in -(r as i64)..=(r as i64) {
            for dx in -(r as i64)..=(r as i64) {
                let nx = (bx + dx).clamp(rx as i64, max_x as i64) as u32;
                let ny = (by + dy).clamp(ry as i64, max_y as i64) as u32;
                let s = sqdiff_at(frame, tpl, nx, ny);
                if s > best.0 {
                    best = (s, nx, ny);
                }
            }
        }
    }
    Some(best)
}

fn mask_score(frame: &Frame, tpl: &MaskTpl, x: u32, y: u32) -> f64 {
    let mut sum_i = 0.0f64;
    let mut sum_i2 = 0.0f64;
    let mut sum_it = 0.0f64;
    for i in 0..tpl.xs.len() {
        let px = ((y + tpl.ys[i] as u32) * frame.width + x + tpl.xs[i] as u32) as usize * 4;
        let r = frame.bgra[px + 2] as f64;
        let g = frame.bgra[px + 1] as f64;
        let b = frame.bgra[px] as f64;
        sum_i += r + g + b;
        sum_i2 += r * r + g * g + b * b;
        let ti = i * 3;
        sum_it += r * tpl.rgb[ti] as f64 + g * tpl.rgb[ti + 1] as f64 + b * tpl.rgb[ti + 2] as f64;
    }
    let cov = sum_it - sum_i * tpl.sum_t / tpl.count;
    let var_i = sum_i2 - sum_i * sum_i / tpl.count;
    if var_i <= 1e-9 {
        0.0
    } else {
        cov / (var_i * tpl.var_t).sqrt()
    }
}

// ---------------------------------------------------------------------------
// 页面、购买面板与奖励弹窗判据
// ---------------------------------------------------------------------------

fn page_ready(frame: &Frame, tpls: &Templates) -> bool {
    let bag = best_ncc(frame, &tpls.bag, [0, 35, 90, 95], 2);
    let tab = best_ncc(frame, &tpls.daily_tab, [80, 1130, 130, 100], 2);
    matches!(bag, Some((s, _, _)) if s >= 0.90) && matches!(tab, Some((s, _, _)) if s >= 0.92)
}

fn panel_open(frame: &Frame, tpls: &Templates) -> bool {
    let cancel = best_ncc(frame, &tpls.nav_cancel, [164, 765, 77, 89], 2);
    let panel = best_ncc(frame, &tpls.nav_panel, [113, 349, 98, 99], 2);
    let qty_roi = [497, 672, 125, 82];
    let q1 = best_ncc(frame, &tpls.nav_quantity, qty_roi, 2);
    let q2 = best_ncc(frame, &tpls.quantity_active, qty_roi, 2);
    let cancel_ok = matches!(cancel, Some((s, _, _)) if s >= 0.92);
    let panel_ok = matches!(panel, Some((s, _, _)) if s >= 0.92);
    let qty_ok =
        matches!(q1, Some((s, _, _)) if s >= 0.92) || matches!(q2, Some((s, _, _)) if s >= 0.92);
    cancel_ok && panel_ok && qty_ok
}

fn reward_popup(frame: &Frame, _tpls: &Templates) -> bool {
    count_green(frame, [0, 484, 720, 16]) >= 2000 && count_green(frame, [0, 784, 720, 16]) >= 2000
}

fn count_green(frame: &Frame, roi: [u32; 4]) -> u32 {
    let x0 = roi[0].min(frame.width);
    let y0 = roi[1].min(frame.height);
    let x1 = roi[0].saturating_add(roi[2]).min(frame.width);
    let y1 = roi[1].saturating_add(roi[3]).min(frame.height);
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            let (r, g, b) = (frame.bgra[p + 2], frame.bgra[p + 1], frame.bgra[p]);
            if r <= 48 && (162..=248).contains(&g) && (100..=224).contains(&b) {
                count += 1;
            }
        }
    }
    count
}

fn count_yellow(frame: &Frame, roi: [u32; 4]) -> u32 {
    let x0 = roi[0].min(frame.width);
    let y0 = roi[1].min(frame.height);
    let x1 = roi[0].saturating_add(roi[2]).min(frame.width);
    let y1 = roi[1].saturating_add(roi[3]).min(frame.height);
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            let (r, g, b) = (frame.bgra[p + 2], frame.bgra[p + 1], frame.bgra[p]);
            if (233..=255).contains(&r) && (205..=239).contains(&g) && (50..=85).contains(&b) {
                count += 1;
            }
        }
    }
    count
}

fn buy_button(frame: &Frame, tpls: &Templates) -> bool {
    let left = best_ncc(frame, &tpls.buy_left, [370, 774, 56, 74], 2);
    let right = best_ncc(frame, &tpls.buy_right, [495, 774, 56, 74], 2);
    matches!(left, Some((s, _, _)) if s >= 0.94)
        && matches!(right, Some((s, _, _)) if s >= 0.94)
        && count_yellow(frame, [383, 786, 153, 46]) >= 4600
}

fn free_price(frame: &Frame, tpls: &Templates) -> bool {
    matches!(best_ncc(frame, &tpls.price_free, [437, 752, 51, 31], 1), Some((s, _, _)) if s >= 0.96)
}

fn panel_currency(frame: &Frame, tpls: &Templates) -> Option<Currency> {
    let roi = [380, 750, 165, 34];
    let clean = unique_currency(
        frame,
        roi,
        &tpls.panel_coin,
        &tpls.panel_diamond,
        &tpls.panel_work,
        2,
    );
    if clean.is_some() {
        return clean;
    }
    unique_currency(
        frame,
        roi,
        &tpls.currency_coin,
        &tpls.currency_diamond,
        &tpls.currency_work,
        2,
    )
}

fn unique_currency(
    frame: &Frame,
    roi: [u32; 4],
    coin: &SimpleTpl,
    diamond: &SimpleTpl,
    work: &SimpleTpl,
    step: u32,
) -> Option<Currency> {
    let c = best_sqdiff(frame, coin, roi, step)
        .map(|v| v.0)
        .unwrap_or(-1.0);
    let d = best_sqdiff(frame, diamond, roi, step)
        .map(|v| v.0)
        .unwrap_or(-1.0);
    let w = best_sqdiff(frame, work, roi, step)
        .map(|v| v.0)
        .unwrap_or(-1.0);
    let scores = [
        (Currency::Coin, c),
        (Currency::Diamond, d),
        (Currency::Work, w),
    ];
    let hits: Vec<Currency> = scores
        .iter()
        .filter(|(_, s)| *s >= 0.90)
        .map(|(k, _)| *k)
        .collect();
    if hits.len() == 1 {
        Some(hits[0])
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 商品格、徽标、图标、币种识别
// ---------------------------------------------------------------------------

const COL_LEFT: [u32; 5] = [13, 156, 299, 442, 585];
const COL_RIGHT: [u32; 5] = [156, 299, 442, 585, 720];
const PRICE_BG: [i32; 3] = [38, 40, 35];
const PRICE_TOL: i32 = 20;
const CELL_W: u32 = 143;
const GRID_TOP: u32 = 400;
const GRID_BOTTOM: u32 = 1130;

fn near_price_bg(r: i32, g: i32, b: i32) -> bool {
    let a = (r - PRICE_BG[0])
        .abs()
        .max((g - PRICE_BG[1]).abs())
        .max((b - PRICE_BG[2]).abs());
    let s = (r - PRICE_BG[2])
        .abs()
        .max((g - PRICE_BG[1]).abs())
        .max((b - PRICE_BG[0]).abs());
    a.min(s) <= PRICE_TOL
}

fn price_span(col: usize) -> (u32, u32) {
    let left = COL_LEFT[col];
    let pitch = COL_RIGHT[col] - left;
    let start = left + (pitch as f64 * 0.06).round() as u32;
    let stop = left + (pitch as f64 * 0.80).round() as u32;
    (start, stop.min(PAGE_WIDTH).max(start + 1))
}

/// 动态检测商品格：以价格框底色、卡片竖描边和亮分隔条为颜色判据，价格框上沿即行锚点。
fn detect_cells(frame: &Frame, tpls: &Templates) -> Vec<Cell> {
    let _ = tpls;
    let y_start = GRID_TOP;
    let y_end = GRID_BOTTOM.min(frame.height);
    if frame.width != PAGE_WIDTH || frame.height != PAGE_HEIGHT || y_end <= y_start + 2 {
        return Vec::new();
    }
    let n = (y_end - y_start) as usize;
    let spans: Vec<(u32, u32)> = (0..5).map(price_span).collect();
    let mut dark_ratio = vec![0.0f64; n];
    let mut frames = vec![0i64; n];
    let mut covered = vec![0.0f64; n];
    let mut union_cols = vec![false; PAGE_WIDTH as usize];
    for (s, e) in &spans {
        for x in *s..*e {
            union_cols[x as usize] = true;
        }
    }
    let union_total: f64 = union_cols.iter().filter(|v| **v).count().max(1) as f64;
    let mut border_row = vec![false; PAGE_WIDTH as usize];
    for (i, y) in (y_start..y_end).enumerate() {
        let base = (y * frame.width) as usize * 4;
        let mut border_cols = 0u32;
        for x in 0..PAGE_WIDTH {
            let p = base + x as usize * 4;
            let b = frame.bgra[p] as i32;
            let g = frame.bgra[p + 1] as i32;
            let r = frame.bgra[p + 2] as i32;
            let lum = (r + g + b) as f64 / 3.0;
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let is_border = lum > 120.0 && (mx - mn) > 50;
            border_row[x as usize] = is_border;
            if is_border && union_cols[x as usize] {
                border_cols += 1;
            }
        }
        covered[i] = border_cols as f64 / union_total;
        // 统计连续边框像素段（长度 >= 2）的条数。
        let mut runs = 0i64;
        let mut run_len = 0u32;
        for x in 0..PAGE_WIDTH {
            if border_row[x as usize] {
                run_len += 1;
            } else {
                if run_len >= 2 {
                    runs += 1;
                }
                run_len = 0;
            }
        }
        if run_len >= 2 {
            runs += 1;
        }
        frames[i] = runs;
        // 每格价格框范围内的底色占比，取第二高。
        let mut ratios = [0.0f64; 5];
        for (col, (s, e)) in spans.iter().enumerate() {
            let mut hit = 0u32;
            for x in *s..*e {
                let p = base + x as usize * 4;
                let b = frame.bgra[p] as i32;
                let g = frame.bgra[p + 1] as i32;
                let r = frame.bgra[p + 2] as i32;
                if near_price_bg(r, g, b) {
                    hit += 1;
                }
            }
            ratios[col] = hit as f64 / (*e - *s) as f64;
        }
        ratios.sort_by(|a, b| a.total_cmp(b));
        dark_ratio[i] = ratios[3];
    }
    let divider: Vec<bool> = covered.iter().map(|v| *v >= 0.40).collect();
    let inside: Vec<bool> = (0..n)
        .map(|i| dark_ratio[i] >= 0.50 && frames[i] >= 4)
        .collect();
    // 允许价格框被数字/图标打断（空档 <= 20 行），但不能跨越亮分隔条。
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;
    let mut last = 0usize;
    for i in 0..n {
        if !inside[i] {
            continue;
        }
        match start {
            None => {
                start = Some(i);
                last = i;
            }
            Some(s) => {
                let gap = i - last - 1;
                let crossed = divider[last + 1..i].iter().any(|v| *v);
                if gap > 20 || crossed {
                    runs.push((s, last));
                    start = Some(i);
                }
                last = i;
            }
        }
    }
    if let Some(s) = start {
        runs.push((s, last));
    }
    let mut price_tops = Vec::new();
    for (top, bottom) in runs {
        let height = bottom - top + 1;
        if !(20..=40).contains(&height) {
            continue;
        }
        let look = top.saturating_sub(6);
        let window_ok = if look < top {
            covered[look..top].iter().copied().fold(0.0f64, f64::max) >= 0.40
        } else {
            false
        };
        if !window_ok {
            continue;
        }
        let price_top = y_start + top as u32;
        if price_tops.last().is_some_and(|p: &u32| price_top < p + 168) {
            continue;
        }
        price_tops.push(price_top);
    }
    let mut cells = Vec::new();
    for (row, price_top) in price_tops.into_iter().enumerate() {
        if price_top < 135 {
            continue;
        }
        let cell_top = price_top - 135;
        for (col, &x) in COL_LEFT.iter().enumerate() {
            let w = if col == 4 { PAGE_WIDTH - x } else { CELL_W };
            cells.push(Cell {
                x,
                y: cell_top,
                w,
                price_top,
                row,
                col,
            });
        }
    }
    cells
}

fn classify_badge(frame: &Frame, cell: &Cell, tpls: &Templates) -> Option<Badge> {
    let cx = cell.x as i64 + 10;
    let cy = cell.y as i64 + 10;
    let candidates: [(Badge, &RgbTpl); 3] = [
        (Badge::Free, &tpls.badge_free),
        (Badge::Off20, &tpls.badge_20),
        (Badge::Off50, &tpls.badge_50),
    ];
    let mut scored: Vec<(Badge, f64)> = Vec::new();
    for (kind, tpl) in candidates {
        let radius = 14i64;
        let base_x = cx - tpl.w as i64 / 2;
        let base_y = cy - tpl.h as i64 / 2;
        let min_x = (base_x - radius).max(0);
        let min_y = (base_y - radius).max(0);
        let max_x = (base_x + radius).min(frame.width as i64 - tpl.w as i64);
        let max_y = (base_y + radius).min(frame.height as i64 - tpl.h as i64);
        if max_x < min_x || max_y < min_y {
            continue;
        }
        let step = 3i64;
        let mut best = (-2.0f64, min_x, min_y);
        let mut y = min_y;
        loop {
            let mut x = min_x;
            loop {
                let s = ncc_at(frame, tpl, x as u32, y as u32);
                if s > best.0 {
                    best = (s, x, y);
                }
                if max_x - x < step {
                    break;
                }
                x += step;
            }
            if max_y - y < step {
                break;
            }
            y += step;
        }
        // 固定粗搜得到的中心再细化；细化时不能跟随刚更新的坐标，否则会一路漂移。
        let center_x = best.1;
        let center_y = best.2;
        for dy in -2i64..=2 {
            for dx in -2i64..=2 {
                let nx = (center_x + dx).clamp(min_x, max_x) as u32;
                let ny = (center_y + dy).clamp(min_y, max_y) as u32;
                let s = ncc_at(frame, tpl, nx, ny);
                if s > best.0 {
                    best = (s, nx as i64, ny as i64);
                }
            }
        }
        scored.push((kind, best.0));
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    if scored.is_empty() {
        return None;
    }
    if scored[0].1 >= 0.90 {
        Some(scored[0].0)
    } else {
        None
    }
}

fn classify_card_currency(frame: &Frame, cell: &Cell, tpls: &Templates) -> Option<Currency> {
    let roi = [cell.x, cell.price_top, 40, 28];
    unique_currency(
        frame,
        roi,
        &tpls.currency_coin,
        &tpls.currency_diamond,
        &tpls.currency_work,
        1,
    )
}

fn match_bell(frame: &Frame, cell: &Cell, tpls: &Templates) -> Option<(BellKind, f64)> {
    let x0 = cell.x;
    let y0 = cell.y;
    let x1 = (cell.x + cell.w).min(frame.width);
    let y1 = cell.price_top.saturating_sub(35).min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut best_silver = -2.0f64;
    let mut best_gold = -2.0f64;
    for (kind, set) in [
        (BellKind::Silver, &tpls.silver),
        (BellKind::Gold, &tpls.gold),
    ] {
        let mut best_kind = -2.0f64;
        for variant in &set.variants {
            let tw = variant.full.w;
            let th = variant.full.h;
            if x1 - x0 < tw || y1 - y0 < th {
                continue;
            }
            let max_x = x1 - tw;
            let max_y = y1 - th;
            let step = 4u32;
            let mut coarse = (-2.0f64, x0, y0);
            let mut y = y0;
            loop {
                let mut x = x0;
                loop {
                    let s = mask_score(frame, &variant.coarse, x, y);
                    if s > coarse.0 {
                        coarse = (s, x, y);
                    }
                    if max_x - x < step {
                        break;
                    }
                    x += step;
                }
                if max_y - y < step {
                    break;
                }
                y += step;
            }
            for dy in -3i64..=3 {
                for dx in -3i64..=3 {
                    let nx = (coarse.1 as i64 + dx).clamp(x0 as i64, max_x as i64) as u32;
                    let ny = (coarse.2 as i64 + dy).clamp(y0 as i64, max_y as i64) as u32;
                    let s = mask_score(frame, &variant.full, nx, ny);
                    if s > best_kind {
                        best_kind = s;
                    }
                }
            }
        }
        match kind {
            BellKind::Silver => best_silver = best_kind,
            BellKind::Gold => best_gold = best_kind,
        }
    }
    if best_silver >= best_gold {
        if best_silver >= 0.88 && best_silver - best_gold >= 0.04 {
            Some((BellKind::Silver, best_silver))
        } else {
            None
        }
    } else if best_gold >= 0.88 && best_gold - best_silver >= 0.04 {
        Some((BellKind::Gold, best_gold))
    } else {
        None
    }
}

fn cell_hash(frame: &Frame, cell: &Cell) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let x1 = (cell.x + cell.w).min(frame.width);
    let y1 = (cell.y + 168).min(frame.height);
    let mut y = cell.y;
    while y < y1 {
        let mut x = cell.x;
        while x < x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            for c in 0..3 {
                hash ^= frame.bgra[p + c] as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
            x += 4;
        }
        y += 4;
    }
    hash
}

fn grid_fingerprint(frame: &Frame, cells: &[Cell]) -> Vec<(u64, u32)> {
    cells
        .iter()
        .map(|c| (cell_hash(frame, c), c.price_top))
        .collect()
}

// ---------------------------------------------------------------------------
// 流程动作
// ---------------------------------------------------------------------------

enum Purchase {
    Bought(Shot),
    Skipped(String),
}

fn wait_market_ready<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    tpls: &Templates,
) -> Result<Option<Shot>, String> {
    let start = Instant::now();
    let mut cleanups = 0u32;
    loop {
        let shot = capture_shot(adb, device)?;
        if page_ready(&shot.img, tpls)
            && !panel_open(&shot.img, tpls)
            && !reward_popup(&shot.img, tpls)
        {
            return Ok(Some(shot));
        }
        if reward_popup(&shot.img, tpls) && cleanups < MAX_IMAGE_ACTIONS {
            tap_base(adb, device, shot.raw_w, shot.raw_h, 360, 1216)?;
            cleanups += 1;
            sleep_ms(250);
            continue;
        }
        if panel_open(&shot.img, tpls) && cleanups < MAX_IMAGE_ACTIONS {
            tap_base(adb, device, shot.raw_w, shot.raw_h, 259, 811)?;
            cleanups += 1;
            sleep_ms(250);
            continue;
        }
        if start.elapsed() >= Duration::from_millis(timeout_ms) {
            return Ok(None);
        }
        sleep_ms(250);
    }
}

fn wait_panel<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    tpls: &Templates,
) -> Result<Option<Shot>, String> {
    let start = Instant::now();
    loop {
        let shot = capture_shot(adb, device)?;
        if panel_open(&shot.img, tpls) {
            return Ok(Some(shot));
        }
        if start.elapsed() >= Duration::from_millis(timeout_ms) {
            return Ok(None);
        }
        sleep_ms(250);
    }
}

fn wait_reward<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    tpls: &Templates,
) -> Result<Option<Shot>, String> {
    let start = Instant::now();
    loop {
        let shot = capture_shot(adb, device)?;
        if reward_popup(&shot.img, tpls) {
            return Ok(Some(shot));
        }
        if start.elapsed() >= Duration::from_millis(timeout_ms) {
            return Ok(None);
        }
        sleep_ms(250);
    }
}

fn cancel_panel<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    raw_w: u32,
    raw_h: u32,
    tpls: &Templates,
) {
    if tap_base(adb, device, raw_w, raw_h, 259, 811).is_ok() {
        let _ = wait_market_ready(adb, device, 4000, tpls);
    }
}

fn reward_close_then_grid<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    reward: &Shot,
    fail_msg: &str,
    tpls: &Templates,
) -> Result<Shot, String> {
    tap_base(adb, device, reward.raw_w, reward.raw_h, 360, 1216)?;
    match wait_market_ready(adb, device, 7000, tpls)? {
        Some(next) => Ok(next),
        None => Err(fail_msg.to_string()),
    }
}

fn claim_free<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    shot: &Shot,
    cell: &Cell,
    tpls: &Templates,
) -> Result<Purchase, String> {
    let cx = cell.x + cell.w / 2;
    let cy = cell.y + 84;
    tap_base(adb, device, shot.raw_w, shot.raw_h, cx, cy)?;
    let Some(panel) = wait_panel(adb, device, 2500, tpls)? else {
        return Ok(Purchase::Skipped(
            "未打开购买面板（可能已售完），已跳过。".into(),
        ));
    };
    if !free_price(&panel.img, tpls) || !buy_button(&panel.img, tpls) {
        cancel_panel(adb, device, panel.raw_w, panel.raw_h, tpls);
        return Ok(Purchase::Skipped(
            "购买面板未通过免费领取校验（没有零价标识或购买按钮），已取消并跳过。".into(),
        ));
    }
    tap_base(adb, device, panel.raw_w, panel.raw_h, 459, 809)?;
    match wait_reward(adb, device, 5000, tpls)? {
        Some(reward) => {
            let next = reward_close_then_grid(
                adb,
                device,
                &reward,
                "已领取免费商品并关闭奖励弹窗，但未能确认返回每日市集，已停止后续购买，请人工核对。",
                tpls,
            )?;
            Ok(Purchase::Bought(next))
        }
        None => {
            let now = capture_shot(adb, device)?;
            if reward_popup(&now.img, tpls) {
                let _ = reward_close_then_grid(adb, device, &now, "x", tpls);
            } else if panel_open(&now.img, tpls) {
                cancel_panel(adb, device, now.raw_w, now.raw_h, tpls);
            }
            Err("已点击免费领取按钮，但未出现奖励弹窗，无法确认领取结果；已停止后续购买，请人工核对。".into())
        }
    }
}

fn buy_paid<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    shot: &Shot,
    cell: &Cell,
    category: PaidCategory,
    tpls: &Templates,
) -> Result<Purchase, String> {
    let cx = cell.x + cell.w / 2;
    let cy = cell.y + 84;
    tap_base(adb, device, shot.raw_w, shot.raw_h, cx, cy)?;
    let Some(panel) = wait_panel(adb, device, 2500, tpls)? else {
        return Ok(Purchase::Skipped(format!(
            "{}：未打开购买面板（可能已售完），已跳过。",
            category.label()
        )));
    };
    if !buy_button(&panel.img, tpls) {
        cancel_panel(adb, device, panel.raw_w, panel.raw_h, tpls);
        return Ok(Purchase::Skipped(format!(
            "{}：购买面板未通过结构校验，已取消并跳过。",
            category.label()
        )));
    }
    if free_price(&panel.img, tpls) {
        cancel_panel(adb, device, panel.raw_w, panel.raw_h, tpls);
        return Ok(Purchase::Skipped(format!(
            "{}：购买面板显示免费价格，与付费铃铛不符，已取消并跳过。",
            category.label()
        )));
    }
    let cur = panel_currency(&panel.img, tpls);
    let expected = category.currency();
    if cur != Some(expected) {
        cancel_panel(adb, device, panel.raw_w, panel.raw_h, tpls);
        let actual = match cur {
            Some(Currency::Coin) => "金币",
            Some(Currency::Diamond) => "钻石",
            Some(Currency::Work) => "打工代币",
            None => "未确认",
        };
        let want = match expected {
            Currency::Coin => "金币",
            Currency::Diamond => "钻石",
            Currency::Work => "打工代币",
        };
        return Ok(Purchase::Skipped(format!(
            "{}：购买面板币种不符（期望{}，实际{}），已取消并跳过。",
            category.label(),
            want,
            actual
        )));
    }
    // 只购买当前默认数量（1 件），不点击数量加号，避免资源超支。
    tap_base(adb, device, panel.raw_w, panel.raw_h, 459, 809)?;
    match wait_reward(adb, device, 6000, tpls)? {
        Some(reward) => {
            let next = reward_close_then_grid(
                adb,
                device,
                &reward,
                "已点击购买并关闭奖励弹窗，但未能确认返回每日市集，已停止后续购买，请人工核对。",
                tpls,
            )?;
            Ok(Purchase::Bought(next))
        }
        None => {
            let now = capture_shot(adb, device)?;
            if reward_popup(&now.img, tpls) {
                let _ = reward_close_then_grid(adb, device, &now, "x", tpls);
            } else if panel_open(&now.img, tpls) {
                cancel_panel(adb, device, now.raw_w, now.raw_h, tpls);
            }
            Err(format!(
                "已点击购买{}，但未出现奖励弹窗，无法确认购买结果；已停止后续购买，请人工核对。",
                category.label()
            ))
        }
    }
}

fn frame_lobby_ready(shot: &Shot) -> bool {
    if shot.raw.width == 1080 && shot.raw.height == 1920 {
        login::lobby_ready(&shot.raw)
    } else {
        let up = resize_frame_bilinear(&shot.raw, 1080, 1920);
        login::lobby_ready(&up)
    }
}

/// 从游戏大厅进入每日市集并执行一轮领取 / 购买，最后尽力返回大厅。
pub fn run<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    options: MarketOptions,
) -> Result<MarketOutcome, String> {
    let started = Instant::now();
    let tpls = templates()?;
    let first = capture_shot(adb, device)?;
    let grid: Option<Shot>;
    if page_ready(&first.img, tpls)
        && !panel_open(&first.img, tpls)
        && !reward_popup(&first.img, tpls)
    {
        grid = Some(first);
    } else if panel_open(&first.img, tpls) || reward_popup(&first.img, tpls) {
        // 残留购买面板或奖励弹窗：先关闭并等待回到每日市集。
        grid = wait_market_ready(adb, device, 6000, tpls)?;
        if grid.is_none() {
            return Err("市集页面残留的弹窗未能关闭，无法开始领取与购买。".into());
        }
    } else if frame_lobby_ready(&first) {
        tap_base(adb, device, first.raw_w, first.raw_h, 111, 990)?;
        grid = wait_market_ready(adb, device, 8000, tpls)?;
        if grid.is_none() {
            return Err(
                "已点击市集入口，但未检测到每日市集页面；请确认模拟器仍停留在游戏大厅后重试。"
                    .into(),
            );
        }
    } else {
        return Err(
            "当前画面既不是每日市集也不是游戏大厅：请先完成登录或手动打开每日市集。".into(),
        );
    }
    let Some(mut shot) = grid else {
        return Err("未能获取每日市集页面截图。".into());
    };
    let mut outcome = MarketOutcome::default();
    let mut free_seen: HashSet<u64> = HashSet::new();
    let mut paid_done: HashSet<PaidCategory> = HashSet::new();
    let mut swipes = 0u32;
    let mut unchanged = 0u32;
    loop {
        loop {
            let cells = detect_cells(&shot.img, tpls);
            if cells.is_empty() {
                outcome
                    .notes
                    .push(format!("第 {} 次滑动后未检测到完整商品格。", swipes));
                break;
            }
            let mut acted = false;
            // 免费商品：带 FREE 徽标且未处理过的格子，逐格领取。
            for cell in &cells {
                if classify_badge(&shot.img, cell, tpls) != Some(Badge::Free) {
                    continue;
                }
                let hash = cell_hash(&shot.img, cell);
                if !free_seen.insert(hash) {
                    continue;
                }
                match claim_free(adb, device, &shot, cell, tpls)? {
                    Purchase::Bought(next) => {
                        outcome.free_claimed += 1;
                        outcome.notes.push(format!(
                            "已领取免费商品（第 {} 行第 {} 列），购买 1 件。",
                            cell.row + 1,
                            cell.col + 1
                        ));
                        shot = next;
                        acted = true;
                        break;
                    }
                    Purchase::Skipped(reason) => {
                        outcome.skipped += 1;
                        outcome.notes.push(format!(
                            "免费商品（第 {} 行第 {} 列）跳过：{}",
                            cell.row + 1,
                            cell.col + 1,
                            reason
                        ));
                    }
                }
            }
            if acted {
                continue;
            }
            // 付费铃铛：先识别徽标 / 币种，再匹配图标；只对已勾选且未尝试过的类别购买 1 件。
            for cell in &cells {
                let badge = classify_badge(&shot.img, cell, tpls);
                if badge == Some(Badge::Free) {
                    continue;
                }
                let currency = classify_card_currency(&shot.img, cell, tpls);
                let eligible = matches!(
                    (badge, currency),
                    (Some(Badge::Off20), Some(Currency::Diamond))
                        | (Some(Badge::Off50), Some(Currency::Diamond))
                        | (None, Some(Currency::Coin))
                );
                if !eligible {
                    continue;
                }
                let Some((bell, _score)) = match_bell(&shot.img, cell, tpls) else {
                    continue;
                };
                let Some(category) = PaidCategory::from_card(bell, badge, currency) else {
                    continue;
                };
                if !category.enabled(&options) || paid_done.contains(&category) {
                    continue;
                }
                paid_done.insert(category);
                match buy_paid(adb, device, &shot, cell, category, tpls)? {
                    Purchase::Bought(next) => {
                        outcome.paid_bought += 1;
                        outcome.notes.push(format!(
                            "已购买{} 1 件（第 {} 行第 {} 列）。",
                            category.label(),
                            cell.row + 1,
                            cell.col + 1
                        ));
                        shot = next;
                        acted = true;
                        break;
                    }
                    Purchase::Skipped(reason) => {
                        outcome.skipped += 1;
                        outcome.notes.push(reason);
                    }
                }
            }
            if acted {
                continue;
            }
            break;
        }
        if swipes >= MAX_SWIPES {
            break;
        }
        let before = grid_fingerprint(&shot.img, &detect_cells(&shot.img, tpls));
        swipe_up(adb, device, shot.raw_w, shot.raw_h)?;
        swipes += 1;
        sleep_ms(800);
        let Some(next) = wait_market_ready(adb, device, 4000, tpls)? else {
            outcome
                .notes
                .push("滑动后未能确认每日市集页面，已结束浏览。".into());
            break;
        };
        let after = grid_fingerprint(&next.img, &detect_cells(&next.img, tpls));
        shot = next;
        if after == before && !before.is_empty() {
            unchanged += 1;
        } else {
            unchanged = 0;
        }
        if unchanged >= 2 {
            break;
        }
    }
    // 尽力返回游戏大厅；返回按钮找不到时不视为购买失败，只记录提示。
    let back = best_ncc(&shot.img, &tpls.nav_back, [0, 1174, 87, 76], 1);
    match back {
        Some((score, x, y)) if score >= 0.92 => {
            let bx = x + tpls.nav_back.w / 2;
            let by = y + tpls.nav_back.h / 2;
            if tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by).is_ok() {
                let deadline = Instant::now() + Duration::from_millis(8000);
                let mut returned = false;
                while Instant::now() < deadline {
                    if let Ok(s) = capture_shot(adb, device) {
                        if frame_lobby_ready(&s) {
                            returned = true;
                            break;
                        }
                    }
                    sleep_ms(250);
                }
                if !returned {
                    outcome
                        .notes
                        .push("已点击市集返回按钮，但未确认回到游戏大厅，请人工核对。".into());
                }
            } else {
                outcome
                    .notes
                    .push("点击市集返回按钮失败，请手动返回游戏大厅。".into());
            }
        }
        _ => {
            outcome
                .notes
                .push("未找到每日市集的返回按钮，请手动返回游戏大厅。".into());
        }
    }
    outcome.elapsed_ms = started.elapsed().as_millis();
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    const SERIAL: &str = "127.0.0.1:16384";
    const COLS: [u32; 5] = [13, 156, 299, 442, 585];
    const ROW_PRICE_TOPS: [u32; 3] = [572, 757, 943];

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct CardSpec {
        badge: Option<Badge>,
        bell: Option<BellKind>,
        currency: Option<Currency>,
    }

    impl CardSpec {
        const PLAIN: Self = Self {
            badge: None,
            bell: None,
            currency: Some(Currency::Diamond),
        };
    }

    const fn spec(
        badge: Option<Badge>,
        bell: Option<BellKind>,
        currency: Option<Currency>,
    ) -> CardSpec {
        CardSpec {
            badge,
            bell,
            currency,
        }
    }

    type Page = [[CardSpec; 5]; 3];

    fn page0() -> Page {
        [
            [
                spec(Some(Badge::Free), None, None),
                spec(
                    Some(Badge::Off20),
                    Some(BellKind::Silver),
                    Some(Currency::Diamond),
                ),
                spec(
                    Some(Badge::Off50),
                    Some(BellKind::Gold),
                    Some(Currency::Diamond),
                ),
                spec(
                    Some(Badge::Off50),
                    Some(BellKind::Silver),
                    Some(Currency::Diamond),
                ),
                spec(
                    Some(Badge::Off20),
                    Some(BellKind::Gold),
                    Some(Currency::Diamond),
                ),
            ],
            [
                CardSpec::PLAIN,
                spec(None, Some(BellKind::Gold), Some(Currency::Diamond)),
                spec(None, Some(BellKind::Silver), Some(Currency::Diamond)),
                CardSpec::PLAIN,
                CardSpec::PLAIN,
            ],
            [CardSpec::PLAIN; 5],
        ]
    }

    fn page1() -> Page {
        [
            [
                spec(None, Some(BellKind::Silver), Some(Currency::Coin)),
                spec(None, Some(BellKind::Gold), Some(Currency::Coin)),
                spec(None, Some(BellKind::Gold), Some(Currency::Diamond)),
                CardSpec::PLAIN,
                CardSpec::PLAIN,
            ],
            [CardSpec::PLAIN; 5],
            [CardSpec::PLAIN; 5],
        ]
    }

    struct Canvas {
        w: u32,
        h: u32,
        px: Vec<[u8; 3]>,
    }

    impl Canvas {
        fn new(w: u32, h: u32, bg: [u8; 3]) -> Self {
            Self {
                w,
                h,
                px: vec![bg; (w * h) as usize],
            }
        }

        fn set(&mut self, x: i64, y: i64, rgb: [u8; 3]) {
            if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
                self.px[(y as u32 * self.w + x as u32) as usize] = rgb;
            }
        }

        fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) {
            for yy in y..y.saturating_add(h) {
                for xx in x..x.saturating_add(w) {
                    self.set(xx as i64, yy as i64, rgb);
                }
            }
        }

        fn image(&self) -> Frame {
            let mut bgra = Vec::with_capacity(self.px.len() * 4);
            for [r, g, b] in &self.px {
                bgra.extend_from_slice(&[*b, *g, *r, 255]);
            }
            Frame {
                width: self.w,
                height: self.h,
                bgra,
            }
        }
    }

    fn round_u8(v: f32) -> u8 {
        v.round().clamp(0.0, 255.0) as u8
    }

    fn blit_rgb(c: &mut Canvas, x: u32, y: u32, t: &RgbTpl) {
        for dy in 0..t.h {
            for dx in 0..t.w {
                let i = ((dy * t.w + dx) * 3) as usize;
                c.set(
                    (x + dx) as i64,
                    (y + dy) as i64,
                    [
                        round_u8(t.rgb[i]),
                        round_u8(t.rgb[i + 1]),
                        round_u8(t.rgb[i + 2]),
                    ],
                );
            }
        }
    }

    fn blit_simple(c: &mut Canvas, x: u32, y: u32, t: &SimpleTpl) {
        for dy in 0..t.h {
            for dx in 0..t.w {
                let i = ((dy * t.w + dx) * 3) as usize;
                c.set(
                    (x + dx) as i64,
                    (y + dy) as i64,
                    [
                        round_u8(t.vals[i]),
                        round_u8(t.vals[i + 1]),
                        round_u8(t.vals[i + 2]),
                    ],
                );
            }
        }
    }

    fn blit_mask(c: &mut Canvas, x: u32, y: u32, t: &MaskTpl) {
        for i in 0..t.xs.len() {
            c.set(
                (x + t.xs[i] as u32) as i64,
                (y + t.ys[i] as u32) as i64,
                [
                    round_u8(t.rgb[i * 3]),
                    round_u8(t.rgb[i * 3 + 1]),
                    round_u8(t.rgb[i * 3 + 2]),
                ],
            );
        }
    }

    fn currency_simple(t: &Templates, cur: Currency) -> &SimpleTpl {
        match cur {
            Currency::Coin => &t.currency_coin,
            Currency::Diamond => &t.currency_diamond,
            Currency::Work => &t.currency_work,
        }
    }

    fn panel_currency_simple(t: &Templates, cur: Currency) -> &SimpleTpl {
        match cur {
            Currency::Coin => &t.panel_coin,
            Currency::Diamond => &t.panel_diamond,
            Currency::Work => &t.panel_work,
        }
    }

    fn draw_card(c: &mut Canvas, t: &Templates, col: usize, price_top: u32, spec: CardSpec) {
        let x = COLS[col];
        let w = if col == 4 { PAGE_WIDTH - x } else { 143 };
        let y = price_top - 135;
        c.rect(x, y, w, 160, [190, 80, 230]);
        c.rect(x + 4, y + 4, w - 8, 152, [85, 70, 110]);
        c.rect(x + 5, price_top - 5, w - 10, 4, [240, 120, 60]);
        c.rect(x + 5, price_top, 111, 25, [38, 40, 35]);
        if let Some(cur) = spec.currency {
            blit_simple(c, x + 10, price_top + 3, currency_simple(t, cur));
        }
        if let Some(badge) = spec.badge {
            let bt = match badge {
                Badge::Free => &t.badge_free,
                Badge::Off20 => &t.badge_20,
                Badge::Off50 => &t.badge_50,
            };
            let cx = x + 15;
            let cy = y + 11;
            blit_rgb(c, cx - bt.w / 2, cy - bt.h / 2, bt);
        }
        if let Some(bell) = spec.bell {
            let set = match bell {
                BellKind::Silver => &t.silver,
                BellKind::Gold => &t.gold,
            };
            let full = &set.variants[3].full;
            let px = x + (w - full.w) / 2;
            let py = y + 18;
            blit_mask(c, px, py, full);
        }
    }

    fn encode_frame(frame: &Frame) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(frame.bgra.len());
        for p in frame.bgra.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut enc = png::Encoder::new(&mut cursor, frame.width, frame.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        cursor.into_inner()
    }

    fn read_rgba(path: &std::path::Path) -> (u32, u32, Vec<[u8; 4]>) {
        let file = std::fs::File::open(path).unwrap();
        let mut dec = png::Decoder::new(std::io::BufReader::new(file));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        let bytes = &buf[..info.buffer_size()];
        let mut px = Vec::with_capacity((info.width * info.height) as usize);
        match info.color_type {
            png::ColorType::Rgba => {
                for c in bytes.as_chunks::<4>().0 {
                    px.push(*c);
                }
            }
            png::ColorType::Rgb => {
                for c in bytes.as_chunks::<3>().0 {
                    px.push([c[0], c[1], c[2], 255]);
                }
            }
            png::ColorType::Grayscale => {
                for &v in bytes {
                    px.push([v, v, v, 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for c in bytes.as_chunks::<2>().0 {
                    px.push([c[0], c[0], c[0], c[1]]);
                }
            }
            other => panic!("unexpected png color type: {other:?}"),
        }
        (info.width, info.height, px)
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum PanelKind {
        Free,
        Paid(Currency),
        NoBuy,
    }

    #[derive(Clone, Copy, Default)]
    struct SimConfig {
        start_lobby: bool,
        start_panel: Option<PanelKind>,
        has_page2: bool,
        reward_ok: bool,
        no_free: bool,
        override_panel: Option<((usize, usize), PanelKind)>,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Mode {
        Lobby,
        Grid,
        Panel(PanelKind),
        Reward,
    }

    struct SimState {
        cfg: SimConfig,
        mode: Mode,
        page: usize,
        mask: u32,
        pending: Option<usize>,
        taps: Vec<(u32, u32)>,
        swipes: Vec<(u32, u32, u32, u32, u32)>,
    }

    struct Shared {
        state: RefCell<SimState>,
        cache: RefCell<HashMap<String, Vec<u8>>>,
        tpls: &'static Templates,
    }

    #[derive(Clone)]
    struct Fake(Rc<Shared>);

    fn sim(cfg: SimConfig) -> (Fake, Rc<Shared>) {
        let mode = if cfg.start_lobby {
            Mode::Lobby
        } else if let Some(k) = cfg.start_panel {
            Mode::Panel(k)
        } else {
            Mode::Grid
        };
        let shared = Rc::new(Shared {
            state: RefCell::new(SimState {
                cfg,
                mode,
                page: 0,
                mask: 0,
                pending: None,
                taps: Vec::new(),
                swipes: Vec::new(),
            }),
            cache: RefCell::new(HashMap::new()),
            tpls: templates().unwrap(),
        });
        (Fake(shared.clone()), shared)
    }

    fn panel_key(k: PanelKind) -> u8 {
        match k {
            PanelKind::Free => 0,
            PanelKind::NoBuy => 1,
            PanelKind::Paid(Currency::Coin) => 2,
            PanelKind::Paid(Currency::Diamond) => 3,
            PanelKind::Paid(Currency::Work) => 4,
        }
    }

    impl Shared {
        fn lobby_frame(&self) -> Frame {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/login/lobby_market.png");
            let (w, h, px) = read_rgba(&path);
            assert_eq!((w, h), (220, 100));
            let mut c = Canvas::new(1080, 1920, [50, 50, 50]);
            for y in 0..h {
                for x in 0..w {
                    let p = px[(y * w + x) as usize];
                    c.set(118 + x as i64, 1458 + y as i64, [p[0], p[1], p[2]]);
                }
            }
            c.image()
        }

        fn grid_frame(&self, page: usize, mask: u32) -> Frame {
            let t = self.tpls;
            let cards = if page == 0 { page0() } else { page1() };
            let no_free = self.state.borrow().cfg.no_free;
            let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [47, 50, 48]);
            for row in 0..3 {
                for (col, spec) in cards[row].iter().enumerate() {
                    let idx = row * 5 + col;
                    let mut spec = *spec;
                    if mask & (1u32 << idx) != 0 || (no_free && page == 0 && idx == 0) {
                        spec = CardSpec::PLAIN;
                    }
                    draw_card(&mut c, t, col, ROW_PRICE_TOPS[row], spec);
                }
            }
            blit_rgb(&mut c, 8, 53, &t.bag);
            blit_rgb(&mut c, 113, 1158, &t.daily_tab);
            blit_rgb(&mut c, 10, 1195, &t.nav_back);
            c.image()
        }

        fn panel_frame(&self, kind: PanelKind) -> Frame {
            let t = self.tpls;
            let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [60, 50, 40]);
            blit_rgb(&mut c, 180, 781, &t.nav_cancel);
            blit_rgb(&mut c, 133, 367, &t.nav_panel);
            blit_rgb(&mut c, 511, 689, &t.nav_quantity);
            match kind {
                PanelKind::Free => blit_rgb(&mut c, 437, 752, &t.price_free),
                PanelKind::Paid(cur) => {
                    blit_simple(&mut c, 400, 756, panel_currency_simple(t, cur))
                }
                PanelKind::NoBuy => blit_simple(&mut c, 400, 756, &t.panel_diamond),
            }
            if kind != PanelKind::NoBuy {
                c.rect(383, 786, 153, 46, [250, 220, 60]);
                blit_rgb(&mut c, 370, 774, &t.buy_left);
                blit_rgb(&mut c, 495, 774, &t.buy_right);
            }
            c.image()
        }

        fn reward_frame() -> Frame {
            let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [15, 30, 30]);
            c.rect(0, 484, PAGE_WIDTH, 16, [20, 200, 140]);
            c.rect(0, 784, PAGE_WIDTH, 16, [20, 200, 140]);
            c.image()
        }

        fn screencap(&self) -> Vec<u8> {
            let (mode, page, mask) = {
                let st = self.state.borrow();
                (st.mode, st.page, st.mask)
            };
            let key = match mode {
                Mode::Lobby => "lobby".to_string(),
                Mode::Grid => format!("grid-{page}-{mask}"),
                Mode::Panel(k) => format!("panel-{}", panel_key(k)),
                Mode::Reward => "reward".to_string(),
            };
            if let Some(bytes) = self.cache.borrow().get(&key) {
                return bytes.clone();
            }
            let frame = match mode {
                Mode::Lobby => self.lobby_frame(),
                Mode::Grid => self.grid_frame(page, mask),
                Mode::Panel(k) => self.panel_frame(k),
                Mode::Reward => Self::reward_frame(),
            };
            let bytes = encode_frame(&frame);
            self.cache.borrow_mut().insert(key, bytes.clone());
            bytes
        }

        fn tap(&self, x: u32, y: u32) {
            let mut st = self.state.borrow_mut();
            st.taps.push((x, y));
            match st.mode {
                Mode::Lobby => {
                    st.page = 0;
                    st.mask = 0;
                    st.pending = None;
                    st.mode = Mode::Grid;
                }
                Mode::Grid => {
                    if (x, y) == (37, 1212) {
                        st.mode = Mode::Lobby;
                        return;
                    }
                    let page = st.page;
                    let mask = st.mask;
                    let cfg = st.cfg;
                    let cards = if page == 0 { page0() } else { page1() };
                    for row in 0..3 {
                        for col in 0..5 {
                            let idx = row * 5 + col;
                            let cell_x = COLS[col];
                            let w = if col == 4 { PAGE_WIDTH - cell_x } else { 143 };
                            let cell_y = ROW_PRICE_TOPS[row] - 135;
                            if x >= cell_x && x < cell_x + w && y >= cell_y && y < cell_y + 135 {
                                if mask & (1u32 << idx) != 0 {
                                    return;
                                }
                                let mut spec = cards[row][col];
                                if cfg.no_free && page == 0 && idx == 0 {
                                    spec = CardSpec::PLAIN;
                                }
                                let actionable = spec.badge.is_some() || spec.bell.is_some();
                                let default_kind = if spec.badge == Some(Badge::Free) {
                                    Some(PanelKind::Free)
                                } else {
                                    spec.currency.map(PanelKind::Paid)
                                };
                                let kind = match cfg.override_panel {
                                    Some(((op, oi), ok)) if op == page && oi == idx => Some(ok),
                                    _ => default_kind,
                                };
                                if let (true, Some(kind)) = (actionable, kind) {
                                    st.pending = Some(idx);
                                    st.mode = Mode::Panel(kind);
                                }
                                return;
                            }
                        }
                    }
                }
                Mode::Panel(kind) => {
                    if (x, y) == (459, 809) {
                        if kind == PanelKind::NoBuy {
                            return;
                        }
                        if st.cfg.reward_ok {
                            if let Some(idx) = st.pending {
                                st.mask |= 1u32 << idx;
                                st.mode = Mode::Reward;
                            }
                        } else {
                            st.mode = Mode::Grid;
                            st.pending = None;
                        }
                    } else if (x, y) == (259, 811) {
                        st.mode = Mode::Grid;
                        st.pending = None;
                    }
                }
                Mode::Reward => {
                    if (x, y) == (360, 1216) {
                        st.mode = Mode::Grid;
                        st.pending = None;
                    }
                }
            }
        }

        fn swipe(&self, x1: u32, y1: u32, x2: u32, y2: u32, d: u32) {
            let mut st = self.state.borrow_mut();
            st.swipes.push((x1, y1, x2, y2, d));
            if st.mode == Mode::Grid && st.page == 0 && st.cfg.has_page2 {
                st.page = 1;
                st.mask = 0;
                st.pending = None;
            }
        }
    }

    impl Transport for Fake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            match args {
                ["devices", "-l"] => Ok(
                    b"List of devices attached\n127.0.0.1:16384\tdevice model:Test transport_id:1\n"
                        .to_vec(),
                ),
                ["-s", SERIAL, "get-state"] => Ok(b"device".to_vec()),
                ["-s", SERIAL, "shell", "getprop", "ro.build.version.sdk"] => Ok(b"31".to_vec()),
                ["-s", SERIAL, "shell", "getprop", "ro.build.version.release"] => {
                    Ok(b"12".to_vec())
                }
                ["-s", SERIAL, "exec-out", "screencap", "-p"] => Ok(self.0.screencap()),
                ["-s", SERIAL, "shell", "input", "tap", x, y] => {
                    let x = x.parse::<u32>().map_err(|e| e.to_string())?;
                    let y = y.parse::<u32>().map_err(|e| e.to_string())?;
                    self.0.tap(x, y);
                    Ok(Vec::new())
                }
                ["-s", SERIAL, "shell", "input", "swipe", x1, y1, x2, y2, d] => {
                    let parsed = [x1, y1, x2, y2, d]
                        .iter()
                        .map(|s| s.parse::<u32>())
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    self.0
                        .swipe(parsed[0], parsed[1], parsed[2], parsed[3], parsed[4]);
                    Ok(Vec::new())
                }
                other => Err(format!("unexpected adb command: {other:?}")),
            }
        }
    }

    fn test_device() -> Device {
        Device {
            serial: SERIAL.to_string(),
            state: "device".to_string(),
            model: "Test".to_string(),
            transport: "1".to_string(),
        }
    }

    fn all_options() -> MarketOptions {
        MarketOptions {
            discount_silver_20: true,
            discount_silver_50: true,
            discount_gold_20: true,
            discount_gold_50: true,
            coin_gold: true,
            coin_silver: true,
        }
    }

    #[test]
    fn synthetic_grid_detects_all_cells_and_classifies_cards() {
        let tpls = templates().unwrap();
        let (_, shared) = sim(SimConfig {
            reward_ok: true,
            has_page2: true,
            ..SimConfig::default()
        });
        let frame = shared.grid_frame(0, 0);
        assert!(page_ready(&frame, tpls));
        assert!(!panel_open(&frame, tpls));
        assert!(!reward_popup(&frame, tpls));
        let cells = detect_cells(&frame, tpls);
        assert_eq!(cells.len(), 15, "cells: {cells:?}");
        let expected = page0();
        for cell in &cells {
            let spec = expected[cell.row][cell.col];
            assert_eq!(
                classify_badge(&frame, cell, tpls),
                spec.badge,
                "badge at {cell:?}"
            );
            assert_eq!(
                classify_card_currency(&frame, cell, tpls),
                spec.currency,
                "currency at {cell:?}"
            );
            let bell = match_bell(&frame, cell, tpls).map(|(b, _)| b);
            assert_eq!(bell, spec.bell, "bell at {cell:?}");
        }
        let frame1 = shared.grid_frame(1, 0);
        let cells1 = detect_cells(&frame1, tpls);
        assert_eq!(cells1.len(), 15, "page1 cells: {cells1:?}");
        let expected1 = page1();
        for cell in &cells1 {
            let spec = expected1[cell.row][cell.col];
            assert_eq!(classify_badge(&frame1, cell, tpls), spec.badge);
            assert_eq!(classify_card_currency(&frame1, cell, tpls), spec.currency);
            assert_eq!(match_bell(&frame1, cell, tpls).map(|(b, _)| b), spec.bell);
        }
        let panel = shared.panel_frame(PanelKind::Paid(Currency::Diamond));
        assert!(panel_open(&panel, tpls));
        assert!(buy_button(&panel, tpls));
        assert!(!free_price(&panel, tpls));
        assert_eq!(panel_currency(&panel, tpls), Some(Currency::Diamond));
        let free_panel = shared.panel_frame(PanelKind::Free);
        assert!(panel_open(&free_panel, tpls));
        assert!(buy_button(&free_panel, tpls));
        assert!(free_price(&free_panel, tpls));
        let no_buy = shared.panel_frame(PanelKind::NoBuy);
        assert!(panel_open(&no_buy, tpls));
        assert!(!buy_button(&no_buy, tpls));
        let reward = Shared::reward_frame();
        assert!(reward_popup(&reward, tpls));
        assert!(!panel_open(&reward, tpls));
        let lobby = shared.lobby_frame();
        assert!(login::lobby_ready(&lobby));
    }

    #[test]
    fn prefab_scale_grid_recognizes_badge_currency_and_bells() {
        // Geometry derived from the v1.7.3 ui_store prefab bundled with the game:
        // StoreProductItem root 264x354, gap 45x50, BG 245x256, ItemIcon 160x160,
        // LabelIcon 64x64 anchored top-left at (20,20), Money 245x64.
        // The 16:9 column pitch measured on real screenshots is 143px, so
        // one prefab design unit is 143 / 309 px.
        let s = 143.0f32 / 309.0;
        let tpls = templates().unwrap();
        let t = tpls;
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [47, 50, 48]);
        let specs: [CardSpec; 5] = [
            spec(Some(Badge::Free), None, None),
            spec(
                Some(Badge::Off20),
                Some(BellKind::Silver),
                Some(Currency::Diamond),
            ),
            spec(
                Some(Badge::Off50),
                Some(BellKind::Gold),
                Some(Currency::Diamond),
            ),
            spec(None, Some(BellKind::Gold), Some(Currency::Coin)),
            spec(None, Some(BellKind::Silver), Some(Currency::Coin)),
        ];
        for row in 0..3u32 {
            let root_top = 444.0 + row as f32 * 186.0;
            let price_top = (root_top + 278.0 * s).round() as u32;
            for col in 0..5usize {
                let root_left = COLS[col] as f32;
                let rw = 264.0 * s;
                let rh = 354.0 * s;
                // Saturated frame border and dark card body as in the synthetic fixture.
                c.rect(
                    root_left as u32,
                    root_top as u32,
                    rw.ceil() as u32,
                    rh.ceil() as u32,
                    [190, 80, 230],
                );
                let bg_x = (root_left + 12.0 * s).round() as u32;
                let bg_y = (root_top + 11.0 * s).round() as u32;
                let bg_w = (245.0 * s).ceil() as u32;
                let bg_h = (256.0 * s).ceil() as u32;
                c.rect(bg_x, bg_y, bg_w, bg_h, [85, 70, 110]);
                // Separator line above the price bar.
                let line_y = (root_top + 271.0 * s).round() as u32;
                let line_w = (257.0 * s).ceil() as u32;
                c.rect(bg_x, line_y, line_w, 2, [240, 120, 60]);
                // Money bar 245x64 at the bottom of the card.
                let money_w = (245.0 * s).ceil() as u32;
                let money_h = (64.0 * s).ceil() as u32;
                c.rect(bg_x, price_top, money_w, money_h, [38, 40, 35]);
                if row != 0 {
                    continue;
                }
                let spec = specs[col];
                if let Some(cur) = spec.currency {
                    let icon_left = (root_left + 4.4 + 7.2).round() as u32;
                    let icon_top = (price_top as f32 + 2.0).round() as u32;
                    blit_simple(&mut c, icon_left, icon_top, currency_simple(t, cur));
                }
                if let Some(badge) = spec.badge {
                    let bt = match badge {
                        Badge::Free => &t.badge_free,
                        Badge::Off20 => &t.badge_20,
                        Badge::Off50 => &t.badge_50,
                    };
                    let cx = root_left + 20.0 * s;
                    let cy = root_top + 20.0 * s;
                    blit_rgb(
                        &mut c,
                        (cx - bt.w as f32 / 2.0).round() as u32,
                        (cy - bt.h as f32 / 2.0).round() as u32,
                        bt,
                    );
                }
                if let Some(bell) = spec.bell {
                    let set = match bell {
                        BellKind::Silver => &t.silver,
                        BellKind::Gold => &t.gold,
                    };
                    // Icon slot 160x160 centered at Money-relative offset (0,9.7) in the 200-slot.
                    let icon_center_x = root_left + 132.0 * s;
                    let icon_center_y = root_top + (177.0 - 38.0 - 9.7) * s;
                    let full = &set.variants[1].full;
                    let px = (icon_center_x - full.w as f32 / 2.0).round() as u32;
                    let py = (icon_center_y - full.h as f32 / 2.0).round() as u32;
                    blit_mask(&mut c, px, py, full);
                }
            }
        }
        let frame = c.image();
        let cells = detect_cells(&frame, t);
        assert_eq!(cells.len(), 15, "cells: {cells:?}");
        for cell in cells.iter().filter(|cell| cell.row == 0) {
            let spec = specs[cell.col];
            assert_eq!(
                classify_badge(&frame, cell, t),
                spec.badge,
                "badge at {cell:?}"
            );
            assert_eq!(
                classify_card_currency(&frame, cell, t),
                spec.currency,
                "currency at {cell:?}"
            );
            assert_eq!(
                match_bell(&frame, cell, t).map(|(b, _)| b),
                spec.bell,
                "bell at {cell:?}"
            );
        }
        let big = resize_frame_bilinear(&frame, 1080, 1920);
        let canvas = to_canvas(&big).unwrap();
        let cells = detect_cells(&canvas, t);
        assert_eq!(cells.len(), 15, "upscaled cells: {cells:?}");
        for cell in cells.iter().filter(|cell| cell.row == 0) {
            let spec = specs[cell.col];
            assert_eq!(
                classify_badge(&canvas, cell, t),
                spec.badge,
                "upscaled badge at {cell:?}"
            );
            assert_eq!(
                classify_card_currency(&canvas, cell, t),
                spec.currency,
                "upscaled currency at {cell:?}"
            );
            assert_eq!(
                match_bell(&canvas, cell, t).map(|(b, _)| b),
                spec.bell,
                "upscaled bell at {cell:?}"
            );
        }
    }

    #[test]
    fn default_options_claim_only_the_free_item_and_return_to_lobby() {
        let cfg = SimConfig {
            reward_ok: true,
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let out = run(&adb, &test_device(), MarketOptions::default()).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 0);
        assert!(out.notes.iter().any(|n| n.contains("已领取免费商品")));
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![(84, 521), (459, 809), (360, 1216), (37, 1212)]
        );
        assert!(st.swipes.len() >= 2);
        assert!(st.swipes.iter().all(|&s| s == (360, 1000, 360, 640, 400)));
        assert_eq!(st.mode, Mode::Lobby);
    }

    #[test]
    fn all_selected_bells_buy_once_and_never_touch_full_price_cards() {
        let cfg = SimConfig {
            reward_ok: true,
            has_page2: true,
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let out = run(&adb, &test_device(), all_options()).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 6, "notes: {:?}", out.notes);
        for label in [
            "20%OFF 金酒铃",
            "50%OFF 金酒铃",
            "50%OFF 银酒铃",
            "20%OFF 银酒铃",
            "金币 银酒铃",
            "金币 金酒铃",
        ] {
            assert_eq!(
                out.notes.iter().filter(|n| n.contains(label)).count(),
                1,
                "label {label} notes: {:?}",
                out.notes
            );
        }
        let st = shared.state.borrow();
        assert_eq!(st.taps.len(), 1 + 7 * 3, "taps: {:?}", st.taps);
        let buys = st.taps.iter().filter(|&&t| t == (459, 809)).count();
        assert_eq!(buys, 7);
        let closes = st.taps.iter().filter(|&&t| t == (360, 1216)).count();
        assert_eq!(closes, 7);
        assert!(!st.taps.contains(&(227, 706)));
        assert!(!st.taps.contains(&(370, 706)));
        assert!(!st.taps.contains(&(533, 713)));
        assert_eq!(st.swipes.len(), 3);
        assert_eq!(st.mode, Mode::Lobby);
    }

    #[test]
    fn coin_bells_are_bought_only_after_scrolling_and_only_when_enabled() {
        let cfg = SimConfig {
            reward_ok: true,
            has_page2: true,
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let options = MarketOptions {
            coin_gold: true,
            coin_silver: true,
            ..MarketOptions::default()
        };
        let out = run(&adb, &test_device(), options).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 2, "notes: {:?}", out.notes);
        assert!(out
            .notes
            .iter()
            .any(|n| n.contains("已购买金币 银酒铃 1 件")));
        assert!(out
            .notes
            .iter()
            .any(|n| n.contains("已购买金币 金酒铃 1 件")));
        assert!(!out.notes.iter().any(|n| n.contains("20%OFF")));
        assert!(!out.notes.iter().any(|n| n.contains("50%OFF")));
        let st = shared.state.borrow();
        assert_eq!(st.swipes.len(), 3);
        assert_eq!(
            st.taps,
            vec![
                (84, 521),
                (459, 809),
                (360, 1216),
                (84, 521),
                (459, 809),
                (360, 1216),
                (227, 521),
                (459, 809),
                (360, 1216),
                (37, 1212),
            ]
        );
        assert_eq!(st.mode, Mode::Lobby);
    }

    #[test]
    fn mismatched_panel_currency_is_cancelled_without_tapping_buy() {
        let cfg = SimConfig {
            reward_ok: true,
            override_panel: Some(((0, 1), PanelKind::Paid(Currency::Coin))),
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let options = MarketOptions {
            discount_silver_20: true,
            ..MarketOptions::default()
        };
        let out = run(&adb, &test_device(), options).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 0);
        assert_eq!(out.skipped, 1);
        assert!(out
            .notes
            .iter()
            .any(|n| n.contains("币种不符（期望钻石，实际金币）")));
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![
                (84, 521),
                (459, 809),
                (360, 1216),
                (227, 521),
                (259, 811),
                (37, 1212),
            ]
        );
        assert_eq!(st.taps.iter().filter(|&&t| t == (459, 809)).count(), 1);
    }

    #[test]
    fn panel_without_buy_button_is_cancelled_and_skipped() {
        let cfg = SimConfig {
            reward_ok: true,
            override_panel: Some(((0, 1), PanelKind::NoBuy)),
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let options = MarketOptions {
            discount_silver_20: true,
            ..MarketOptions::default()
        };
        let out = run(&adb, &test_device(), options).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 0);
        assert_eq!(out.skipped, 1);
        assert!(out
            .notes
            .iter()
            .any(|n| n.contains("购买面板未通过结构校验")));
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![
                (84, 521),
                (459, 809),
                (360, 1216),
                (227, 521),
                (259, 811),
                (37, 1212),
            ]
        );
    }

    #[test]
    fn missing_reward_after_buy_stops_without_retry_or_further_purchases() {
        let cfg = SimConfig {
            reward_ok: false,
            no_free: true,
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let options = MarketOptions {
            discount_silver_20: true,
            discount_silver_50: true,
            ..MarketOptions::default()
        };
        let err = run(&adb, &test_device(), options).unwrap_err();
        assert!(
            err.contains("已点击购买20%OFF 银酒铃，但未出现奖励弹窗"),
            "err: {err}"
        );
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![(227, 521), (459, 809)]);
        assert_eq!(st.mode, Mode::Grid);
        assert_eq!(st.mask, 0);
    }

    #[test]
    fn lobby_entry_tap_opens_daily_market() {
        let cfg = SimConfig {
            reward_ok: true,
            start_lobby: true,
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let out = run(&adb, &test_device(), MarketOptions::default()).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 0);
        let st = shared.state.borrow();
        assert_eq!(st.taps.first(), Some(&(167, 1485)));
        assert_eq!(st.mode, Mode::Lobby);
    }

    #[test]
    fn residual_purchase_panel_is_closed_before_starting() {
        let cfg = SimConfig {
            reward_ok: true,
            start_panel: Some(PanelKind::Free),
            ..SimConfig::default()
        };
        let (fake, shared) = sim(cfg);
        let adb = Adb(fake);
        let out = run(&adb, &test_device(), MarketOptions::default()).unwrap();
        assert_eq!(out.free_claimed, 1);
        assert_eq!(out.paid_bought, 0);
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![(259, 811), (84, 521), (459, 809), (360, 1216), (37, 1212),]
        );
        assert_eq!(st.mode, Mode::Lobby);
    }

    #[test]
    fn upscaled_1080p_capture_still_detects_grid_and_cards() {
        let tpls = templates().unwrap();
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [47, 50, 48]);
        for (col, spec) in page0()[0].iter().enumerate() {
            draw_card(&mut c, tpls, col, ROW_PRICE_TOPS[0], *spec);
        }
        blit_rgb(&mut c, 8, 53, &tpls.bag);
        blit_rgb(&mut c, 113, 1158, &tpls.daily_tab);
        blit_rgb(&mut c, 10, 1195, &tpls.nav_back);
        let big = resize_frame_bilinear(&c.image(), 1080, 1920);
        let canvas = to_canvas(&big).unwrap();
        assert!(page_ready(&canvas, tpls));
        let cells = detect_cells(&canvas, tpls);
        assert_eq!(cells.len(), 5, "cells: {cells:?}");
        for (col, spec) in page0()[0].iter().enumerate() {
            let cell = cells.iter().find(|c| c.col == col).unwrap();
            assert_eq!(
                classify_badge(&canvas, cell, tpls),
                spec.badge,
                "badge col {col}"
            );
            assert_eq!(
                classify_card_currency(&canvas, cell, tpls),
                spec.currency,
                "currency col {col}"
            );
            assert_eq!(
                match_bell(&canvas, cell, tpls).map(|(b, _)| b),
                spec.bell,
                "bell col {col}"
            );
        }
    }
}
