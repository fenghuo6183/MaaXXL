//! One explicitly selected, local template pack for a Chinese script and page.
//! No action nodes, screenshot persistence or device access.
use crate::adb::{decode, Frame, MAX_IMAGE_BYTES};
use serde::Deserialize;
use std::{fs::File, io::Read, path::Path};

const STATES: [(&str, &str); 4] = [
    ("claimable", "可领"),
    ("claimed", "已领"),
    ("incomplete", "未完成"),
    ("paid", "付费"),
];

#[derive(Clone, Copy, Deserialize)]
struct Area(u32, u32, u32, u32);

impl Area {
    fn project(self, [cw, ch]: [u32; 2], image: &Frame) -> [u32; 4] {
        // Round both edges outwards so a partial pixel stays inside the box.
        fn span(start: u32, length: u32, base: u32, size: u32) -> (u32, u32) {
            let base = u64::from(base);
            let scale = |n: u32| u64::from(n) * u64::from(size);
            let first = ((scale(start) / base) as u32).min(size);
            let end = (scale(start + length).div_ceil(base) as u32).min(size);
            (first, end - first)
        }

        let Area(x, y, w, h) = self;
        let (left, width) = span(x, w, cw, image.width);
        let (top, height) = span(y, h, ch, image.height);
        [left, top, width, height]
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    version: u8,
    source: String,
    language: String,
    page: String,
    canvas: [u32; 2],
    anchors: [Area; 2],
    buttons: Vec<Area>,
    /// Optional state subset for pages that do not contain all four buttons.
    /// When omitted, all four default states are required (backward compatible).
    #[serde(default)]
    states: Option<Vec<String>>,
}

impl Layout {
    fn validate(&self) -> Result<(), String> {
        if !matches!(self.language.as_str(), "zh-Hans" | "zh-Hant") {
            return Err("模板仅支持简体中文（zh-Hans）和繁体中文（zh-Hant）。".into());
        }
        if self.version != 1
            || !matches!(self.source.as_str(), "local" | "synthetic")
            || !matches!(self.page.as_str(), "daily" | "login")
        {
            return Err("不支持的模板版本、来源或页面。".into());
        }
        if let Some(states) = &self.states {
            if states.is_empty() {
                return Err("模板至少需要声明一种按钮状态。".into());
            }
            for (i, name) in states.iter().enumerate() {
                if !STATES.iter().any(|(key, _)| key == name) {
                    return Err(format!(
                        "未知的按钮状态：{name}。只支持 claimable、claimed、incomplete、paid。"
                    ));
                }
                if states[..i].contains(name) {
                    return Err(format!("按钮状态重复：{name}。"));
                }
            }
        }
        let [w, h] = self.canvas;
        if w > 16384 || h > 16384 || !(1..=12).contains(&self.buttons.len()) {
            return Err("画布过大或按钮行数不在 1 到 12 之间。".into());
        }
        let areas: Vec<_> = self.anchors.iter().chain(&self.buttons).copied().collect();
        for (i, &Area(x, y, a, b)) in areas.iter().enumerate() {
            if !(8..=w).contains(&a)
                || !(8..=h).contains(&b)
                || x > w - a
                || y > h - b
                || a * b > 250_000
            {
                return Err("模板区域越界或尺寸不合适。".into());
            }
            if areas[..i]
                .iter()
                .any(|&Area(u, v, c, d)| x < u + c && u < x + a && y < v + d && v < y + b)
            {
                return Err("页面标记和按钮区域不能重叠。".into());
            }
            if i >= 2 && (a, b) != (self.buttons[0].2, self.buttons[0].3) {
                return Err("各行按钮区域宽高必须相同。".into());
            }
        }
        Ok(())
    }
}

pub struct Profile {
    layout: Layout,
    anchors: [Frame; 2],
    buttons: Vec<Frame>,
    labels: Vec<&'static str>,
}

#[derive(Debug)]
pub struct Inspection {
    pub text: String,
    /// In template order, empty when the page cannot be verified.
    pub rows: Vec<InspectionRow>,
}

impl Inspection {
    fn rejected(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            rows: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionRow {
    pub label: &'static str,
    /// `[x, y, width, height]` in pixels of the inspected image.
    pub rect: [u32; 4],
}

fn read_local(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let failed = "请选择可读取的本机文件。";
    if path
        .to_string_lossy()
        .replace('/', "\\")
        .starts_with("\\\\")
        || !path.is_file()
    {
        return Err(failed.into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| failed)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failed)?;
    if bytes.len() > limit {
        return Err("文件过大。".into());
    }
    Ok(bytes)
}

pub fn open_png(path: &Path) -> Result<Frame, String> {
    decode(&read_local(path, MAX_IMAGE_BYTES)?)
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self, String> {
        let data = read_local(path, 32_768)?;
        let layout: Layout =
            serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
                .map_err(|e| format!("模板配置无效，请检查第 {} 行。", e.line()))?;
        let dir = path.parent().ok_or("找不到模板目录。")?;
        let load = |name: &str, Area(_, _, w, h): Area| -> Result<Frame, String> {
            let filename = format!("{name}.png");
            let bytes = read_local(&dir.join(&filename), 2_000_000)
                .map_err(|_| format!("无法读取 {filename}。"))?;
            if bytes.get(16..20) != Some(&w.to_be_bytes())
                || bytes.get(20..24) != Some(&h.to_be_bytes())
            {
                return Err(format!("{filename} 应为 {w}×{h}。"));
            }
            decode(&bytes).map_err(|e| format!("{filename} · {e}"))
        };
        layout.validate()?;
        let anchors = [
            load("anchor1", layout.anchors[0])?,
            load("anchor2", layout.anchors[1])?,
        ];
        let selected: Vec<(&'static str, &'static str)> = STATES
            .iter()
            .copied()
            .filter(|(name, _)| match &layout.states {
                Some(states) => states.iter().any(|declared| declared == name),
                None => true,
            })
            .collect();
        let buttons: Vec<Frame> = selected
            .iter()
            .map(|(name, _)| load(name, layout.buttons[0]))
            .collect::<Result<_, _>>()?;
        for frame in anchors.iter().chain(&buttons) {
            if !has_detail(frame) {
                return Err("模板过于单一，请截取带图标或文字的区域。".into());
            }
        }
        for (i, t) in buttons.iter().enumerate() {
            if buttons[..i].iter().any(|other| t.bgra == other.bgra) {
                return Err("不同状态使用了相同的按钮图。".into());
            }
        }
        Ok(Self {
            layout,
            anchors,
            buttons,
            labels: selected.iter().map(|(_, label)| *label).collect(),
        })
    }

    pub fn synthetic(&self) -> bool {
        self.layout.source == "synthetic"
    }

    fn page(&self) -> &'static str {
        if self.layout.page == "daily" {
            "日常任务"
        } else {
            "登录奖励"
        }
    }

    pub fn description(&self) -> String {
        let kind = if self.synthetic() {
            "合成示例"
        } else {
            "本机模板"
        };
        let language = if self.layout.language == "zh-Hans" {
            "简体中文"
        } else {
            "繁体中文"
        };
        format!("{kind} · {language} · {}", self.page())
    }

    pub fn inspect(&self, image: &Frame) -> String {
        self.inspect_rows(image).text
    }

    /// Build the report and row locations in one pass, including uncertain rows.
    pub fn inspect_rows(&self, image: &Frame) -> Inspection {
        let [w, h] = self.layout.canvas;
        let sx = image.width as f64 / w as f64;
        let sy = image.height as f64 / h as f64;
        if !(0.5..=3.).contains(&sx)
            || (sx / sy - 1.).abs() > 0.003
            || image.bgra.len() as u64 != 4 * image.width as u64 * image.height as u64
        {
            return Inspection::rejected("无法判断 · 画面比例或尺寸不符");
        }
        for (i, (&area, template)) in self.layout.anchors.iter().zip(&self.anchors).enumerate() {
            if self.distance(image, area, template) > 0.075 {
                return Inspection::rejected(format!("无法判断 · 页面标记 {} 不符", i + 1));
            }
        }
        let mut text = format!("页面 · {}  /  双标记匹配", self.page());
        let mut rows = Vec::with_capacity(self.layout.buttons.len());
        for (i, &area) in self.layout.buttons.iter().enumerate() {
            let mut scores: Vec<_> = self
                .buttons
                .iter()
                .map(|t| self.distance(image, area, t))
                .zip(self.labels.iter().copied())
                .collect();
            scores.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (best, label) = scores[0];
            let label = if best > 0.075 {
                "无法判断（不匹配）"
            } else if scores.len() > 1 && scores[1].0 < best * 1.5 + 0.025 {
                "无法判断（相似）"
            } else {
                label
            };
            text.push_str(&format!("\r\n第 {} 行 · {label}", i + 1));
            rows.push(InspectionRow {
                label,
                rect: area.project(self.layout.canvas, image),
            });
        }
        Inspection { text, rows }
    }

    fn distance(&self, image: &Frame, Area(x, y, w, h): Area, template: &Frame) -> f64 {
        let [cw, ch] = self.layout.canvas;
        let project = |n: u32, size: u32, base: u32| {
            ((2 * n + 1) as u64 * size as u64 / (2 * base as u64)) as usize
        };
        // A small change (e.g. a price) must not disappear into a large
        // matching background. Measure the worst tile as well as global RMS.
        let mut sum = 0f64;
        let mut worst = 0f64;
        let mut tiles = vec![0f64; w.div_ceil(8) as usize];
        for j in 0..h {
            let row = project(y + j, image.height, ch) * image.width as usize;
            for i in 0..w {
                let a = 4 * (row + project(x + i, image.width, cw));
                let b = 4 * (j * w + i) as usize;
                for k in 0..3 {
                    let d = image.bgra[a + k] as f64 - template.bgra[b + k] as f64;
                    tiles[(i / 8) as usize] += d * d;
                }
            }
            if (j + 1) % 8 == 0 || j + 1 == h {
                for tile in &mut tiles {
                    sum += *tile;
                    worst = worst.max(*tile);
                    *tile = 0.;
                }
            }
        }
        (sum / (3 * w * h) as f64)
            .sqrt()
            .max(0.4 * (worst / 192.).sqrt())
            / 255.
    }
}

pub(crate) fn has_detail(t: &Frame) -> bool {
    let n = (t.width * t.height) as f64;
    (0..3).any(|channel| {
        let (sum, squares) = t
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[channel] as f64)
            .fold((0., 0.), |(s, q), v| (s + v, q + v * v));
        squares / n - (sum / n).powi(2) >= 16. * 16.
    })
}
