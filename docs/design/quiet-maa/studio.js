"use strict";

const $ = id => document.getElementById(id);
const symbols = {
  shield: "M12 2 4 5v6q0 7 8 11 8-4 8-11V5Z M8.5 12l2.3 2.3 4.9-5",
  moon: "M20.8 14.3A9 9 0 0 1 9.7 3.2a9 9 0 1 0 11.1 11.1Z",
  sun: "M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
  expand: "M8 3H3v5m13-5h5v5M3 16v5h5m8 0h5v-5",
  collapse: "M3 8h5V3m8 0v5h5M3 16h5v5m8 0v-5h5",
  layout: "M3 4h18v16H3ZM3 9h18M10 9v11",
  device: "M4 4h16q1 0 1 1v10q0 1-1 1H4q-1 0-1-1V5q0-1 1-1ZM12 16v4M8 20h8",
  layers: "m12 3 10 5-10 5L2 8ZM2 12l10 5 10-5M2 16l10 5 10-5",
  settings: "m9 4 .8-2h4.4l.8 2 2.3 1.4 2.3-.2 2.2 3.9-1.3 1.7v2.4l1.3 1.7-2.2 3.9-2.3-.2L15 20l-.8 2H9.8L9 20l-2.3-1.4-2.3.2-2.2-3.9 1.3-1.7v-2.4L2.2 9.1l2.2-3.9 2.3.2ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
  info: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 11v5M12 7.8v.4",
  folder: "M3 10V5h6l2 2h8v3M3 10h19l-3 10H2Z",
  camera: "M3 7h4l2-3h6l2 3h4v13H3ZM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z",
  swap: "M3 8h17l-4-4M21 16H4l4 4",
  more: "M5 12h.5m6.25 0h.5m6.25 0h.5",
  scan: "M8 3H3v5m13-5h5v5M3 16v5h5m8 0h5v-5M8 12h8m-4-4v8",
  image: "M3 4h18v16H3ZM3 17l5-5 4 4 3-3 6 6M17 9a2 2 0 1 1-4 0 2 2 0 1 1 4 0Z",
  minus: "M5 12h14",
  plus: "M5 12h14M12 5v14",
  fit: "M9 9 3 3m0 5V3h5m7 6 6-6m-5 0h5v5M9 15l-6 6m0-5v5h5m7-6 6 6m-5 0h5v-5",
  trash: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
  lock: "M5 10h14v11H5ZM8 10V7a4 4 0 1 1 8 0v3M12 14v3",
  claimable: "M3 10h18v3H3ZM5 13v8h14v-8M12 10v11M12 10C1 10 5 0 9 4q3 3 3 6Zm0 0c11 0 7-10 3-6q-3 3-3 6Z",
  claimed: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM8 12l3 3 5-6",
  incomplete: "M21 12a9 9 0 1 1-9-9M12 7v5l3 2M16 4l.1.1M20 8l.1.1",
  paid: "M3 3h9l10 10-9 9L3 12ZM7.8 7.8h.4v.4h-.4Z",
  unknown: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM9 9a3 3 0 1 1 5 2.2q-2 1.3-2 2.8M12 17v.1",
};

function drawIcon(node, name) {
  node.dataset.icon = name;
  node.setAttribute("aria-hidden", "true");
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", name === "more" ? 3 : 1.8);
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", symbols[name]);
  svg.append(path);
  node.replaceChildren(svg);
  return node;
}
document.querySelectorAll("[data-icon]").forEach(node => drawIcon(node, node.dataset.icon));
const icon = name => drawIcon(document.createElement("i"), name);
const tasks = [
  ["每日登录", "可领", "claimable"],
  ["完成一次巡逻", "已领", "claimed"],
  ["收集三份补给", "未完成", "incomplete"],
  ["月卡补给", "付费", "paid"],
  ["查收邮件", "无法判断", "unknown"],
];
const devices = [
  ["MuMu 模拟器 12", "127.0.0.1:16384"],
  ["MuMu 模拟器 12-1", "127.0.0.1:16416"],
];
let device = 0;
let connected = true;
let template = "daily";
let selected = 0;
let showFrame = true;
let picture = null;
let loading = false;
let generation = 0;
let scale = 1;
let fit = true;
const stage = $("stage");
const frame = $("frame");
const scene = $("scene");
const focusBox = $("focus");
const status = text => { $("statusText").textContent = text; };
const matched = () => picture?.demo && template === "daily";

const rows = tasks.map(([name, label, type], i) => {
  const button = document.createElement("button");
  button.className = "result-row";
  const number = document.createElement("span");
  number.className = "row-index";
  number.textContent = String(i + 1).padStart(2, "0");
  const title = document.createElement("span");
  title.className = "row-name";
  title.textContent = name;
  const state = document.createElement("span");
  state.className = "state " + type;
  state.append(icon(type), label);
  button.append(number, title, state);
  button.addEventListener("click", () => select(i));
  button.addEventListener("keydown", event => {
    const next = {ArrowUp: i - 1, ArrowDown: i + 1, Home: 0, End: tasks.length - 1}[event.key];
    if (next === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    select(Math.max(0, Math.min(tasks.length - 1, next)));
    rows[selected].focus();
  });
  $("rows").append(button);
  return button;
});
$("rowCount").textContent = "共 " + rows.length + " 行";

function locate(scroll = false) {
  focusBox.hidden = !matched() || !showFrame;
  if (focusBox.hidden) return;
  // Source pixels in scene.svg, with 3 px clearance outside each row.
  const top = 154 + 108 * selected - 3;
  focusBox.style.left = 29 / 1280 * 100 + "%";
  focusBox.style.top = top / 720 * 100 + "%";
  focusBox.style.width = 1222 / 1280 * 100 + "%";
  focusBox.style.height = 102 / 720 * 100 + "%";
  if (scroll && !fit) {
    stage.scrollTop = (top + 51) * scale - stage.clientHeight / 2;
    stage.scrollLeft = 1248 * scale - stage.clientWidth + 10;
  }
}

function select(i, announce = true) {
  if (!matched()) return;
  selected = i;
  rows.forEach((row, index) => {
    row.setAttribute("aria-pressed", index === i);
    row.tabIndex = index === i ? 0 : -1;
  });
  locate(true);
  if (announce) status("第 " + (i + 1) + " 行 · " + tasks[i][0] + " · " + tasks[i][1]);
}

function sizePicture() {
  if (!picture) return;
  if (fit) {
    scale = Math.min((stage.clientWidth - 32) / picture.width, (stage.clientHeight - 32) / picture.height, 1);
  }
  frame.style.width = picture.width * scale + "px";
  frame.style.height = picture.height * scale + "px";
  $("zoomText").textContent = Math.round(scale * 1000) / 10 + "%";
  $("fitBtn").setAttribute("aria-pressed", fit);
  $("originalBtn").setAttribute("aria-pressed", !fit && scale === 1);
  $("zoomOut").disabled = scale <= .05;
  $("zoomIn").disabled = scale >= 4;
  locate(true);
}
new ResizeObserver(sizePicture).observe(stage);
function zoom(value) {
  if (!picture) return;
  fit = value === null;
  if (!fit) scale = Math.max(.05, Math.min(4, value));
  sizePicture();
}
$("fitBtn").onclick = () => zoom(null);
$("originalBtn").onclick = () => zoom(1);
$("zoomOut").onclick = () => zoom(scale / 1.25);
$("zoomIn").onclick = () => zoom(scale * 1.25);

function render(error = "") {
  $("deviceName").textContent = devices[device][0];
  $("address").textContent = devices[device][1];
  $("online").textContent = connected ? "已连接" : "未连接";
  $("online").classList.toggle("offline", !connected);
  $("captureBtn").disabled = !connected || loading;
  $("captureBtn").title = connected ? "获取演示设备的示例截图" : "请先连接演示设备";
  $("clearBtn").disabled = !picture && !loading;
  $("previewTitle").textContent = picture && !picture.demo ? "图片预览" : "截图预览";
  $("sourceText").textContent = picture
    ? (picture.demo ? "示例截图" : "本机 PNG") + " · " + picture.width + " × " + picture.height : "";
  frame.hidden = !picture;
  $("placeholder").hidden = !!picture;
  $("placeholderText").textContent = loading ? "正在读取画面…" : error || "暂无画面";
  for (const id of ["fitBtn", "originalBtn", "zoomIn", "zoomOut"]) $(id).disabled = !picture;
  if (!picture) {
    $("zoomText").textContent = "—";
    $("fitBtn").setAttribute("aria-pressed", "false");
    $("originalBtn").setAttribute("aria-pressed", "false");
  }
  $("focusBtn").disabled = !matched();
  $("focusBtn").setAttribute("aria-pressed", !!matched() && showFrame);
  $("showFrame").checked = showFrame;
  $("templateText").textContent = template === "none" ? "未加载模板" : "日常任务 · 简体中文";
  $("wrongPage").disabled = !matched();
  $("clearTemplate").disabled = template === "none";
  $("loadTemplate").disabled = template === "daily";
  $("rows").hidden = $("rowHint").hidden = !matched();
  $("message").hidden = !!matched();
  const badge = $("matchPill");
  if (matched()) {
    badge.className = "match";
    badge.replaceChildren(icon("claimed"), "双标记匹配");
    select(selected, false);
  } else {
    rows.forEach(row => row.setAttribute("aria-pressed", "false"));
    const recovery = $("recoverBtn");
    const wrong = picture?.demo && template === "wrong";
    badge.className = wrong ? "match warning" : "match idle";
    let state;
    if (loading) state = ["读取中", "正在读取画面…", "清空可取消读取。"];
    else if (error) state = ["读取失败", "无法打开图片", error, "重新选择", openFile];
    else if (!picture && !connected) state = ["等待画面", "设备未连接", "也可以直接打开本机 PNG。", "选择设备", () => openDialog("deviceDialog")];
    else if (!picture) state = ["等待画面", "暂无截图", "打开 PNG 或获取一张示例截图。"];
    else if (!picture.demo) state = ["仅预览", "本机图片仅供查看", "演示模板仅适用于示例截图。", "重新选择", openFile];
    else if (template === "none") state = ["等待模板", "未加载模板", "已保留截图，加载模板后可查看结果。", "加载模板", restore];
    else state = ["页面不符", "页面标记 2 不符", "旧结论已清除，原图仍可查看。", "恢复模板", restore];
    const [tag, reason, detail, name, action] = state;
    badge.textContent = tag;
    $("reason").textContent = reason;
    $("detail").textContent = detail;
    recovery.hidden = !action;
    recovery.textContent = name || "";
    recovery.onclick = action || null;
    locate();
  }
  sizePicture();
}

// A pending decode must not replace a newer image or undo a clear.
function releasePicture() {
  generation++;
  scene.removeAttribute("src");
  if (picture && !picture.demo) URL.revokeObjectURL(picture.url);
  picture = null;
  fit = true;
  selected = 0;
  loading = false;
}
function clearPicture() {
  releasePicture();
  render();
  status("画面已清空");
}
async function readPicture(file = null) {
  releasePicture();
  const ticket = generation;
  const demo = !file;
  loading = true;
  render();
  status(demo ? "正在获取示例截图…" : "正在打开本机图片…");
  let url;
  try {
    if (demo) {
      await new Promise(resolve => setTimeout(resolve, 320));
      if (ticket !== generation) return;
      url = "scene.svg";
    } else {
      const bytes = new Uint8Array(await file.slice(0, 8).arrayBuffer());
      if (ticket !== generation) return;
      if (bytes.join() !== "137,80,78,71,13,10,26,10") throw new Error("PNG");
      url = URL.createObjectURL(file);
    }
    const decoded = new Image();
    decoded.src = url;
    await decoded.decode();
    if (ticket !== generation) return;
    scene.src = url;
    scene.alt = demo ? "日常任务示例，五行任务及进度、奖励和状态" : "本机 PNG 预览";
    picture = { url, demo, width: decoded.naturalWidth, height: decoded.naturalHeight };
    loading = false;
    render();
    status(demo ? "已获取示例截图" + (matched() ? " · 已定位第 1 行" : "") : "已打开本机图片 · 仅预览");
  } catch {
    if (ticket !== generation) return;
    loading = false;
    const error = demo ? "请确认示例图 scene.svg 与原型位于同一目录。" : "请选择完整、可读取的 PNG 文件。";
    render(error);
    status(error);
  } finally {
    if (!demo && url && picture?.url !== url) URL.revokeObjectURL(url);
  }
}
function openFile() { $("fileInput").click(); }
$("openBtn").onclick = openFile;
$("fileInput").onchange = event => {
  const [file] = event.target.files;
  event.target.value = "";
  if (file) readPicture(file);
};
$("captureBtn").onclick = () => readPicture();
$("clearBtn").onclick = clearPicture;

function changeTemplate(mode, message) {
  template = mode;
  selected = 0;
  $("templateDialog").close();
  render();
  status(message);
}
function restore() { changeTemplate("daily", "已加载日常任务模板"); }
$("loadTemplate").onclick = restore;
$("clearTemplate").onclick = () => changeTemplate("none", "模板已移除 · 已清除识别结果");
$("wrongPage").onclick = () => changeTemplate("wrong", "无法判断 · 页面标记 2 不符");

function switchDevice(index, online) {
  if (picture?.demo || loading) releasePicture();
  device = index;
  connected = online;
  $("deviceDialog").close();
  render();
  status((online ? "已连接演示设备 · " : "已断开演示设备 · ") + devices[index][0]);
}
devices.forEach(([name, address], index) => {
  const option = document.createElement("button");
  const endpoint = document.createElement("span");
  endpoint.textContent = address;
  option.append(name, endpoint);
  option.onclick = () => switchDevice(index, true);
  $("devices").append(option);
});
$("disconnect").onclick = () => switchDevice(device, !connected);

function openDialog(id) {
  if (id === "deviceDialog") {
    $("disconnect").textContent = connected ? "断开连接" : "连接";
    [...$("devices").children].forEach((option, i) => {
      option.setAttribute("aria-pressed", connected && device === i);
      option.disabled = connected && device === i;
    });
  }
  $(id).showModal();
}
document.querySelectorAll("[data-dialog]").forEach(button => {
  button.setAttribute("aria-haspopup", "dialog");
  button.onclick = () => openDialog(button.dataset.dialog);
});
$("homeBtn").onclick = () => {
  if (matched()) rows[selected].focus();
  else $("openBtn").focus();
};
function setTheme(dark) {
  document.documentElement.classList.toggle("dark", dark);
  $("darkMode").checked = dark;
  const button = $("themeBtn");
  drawIcon(button.firstElementChild, dark ? "sun" : "moon");
  button.title = dark ? "切换到浅色主题" : "切换到深色主题";
  button.setAttribute("aria-label", button.title);
}
$("themeBtn").onclick = () => setTheme(!$("darkMode").checked);
$("darkMode").onchange = event => setTheme(event.target.checked);
$("opaque").onchange = event => document.documentElement.classList.toggle("opaque", event.target.checked);
function toggleFrame() {
  showFrame = !showFrame;
  $("showFrame").checked = showFrame;
  $("focusBtn").setAttribute("aria-pressed", !!matched() && showFrame);
  locate(true);
  status(showFrame ? "已开启定位框" : "已隐藏定位框");
}
$("showFrame").onchange = $("focusBtn").onclick = toggleFrame;
const fullBtn = $("fullBtn");
fullBtn.hidden = !document.fullscreenEnabled;
fullBtn.onclick = async () => {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen();
  } catch {
    status("浏览器未允许全屏，仍可在窗口内预览");
  }
};
document.addEventListener("fullscreenchange", () => {
  const full = !!document.fullscreenElement;
  drawIcon(fullBtn.firstElementChild, full ? "collapse" : "expand");
  fullBtn.title = full ? "退出全屏" : "全屏显示";
  fullBtn.setAttribute("aria-label", fullBtn.title);
});
readPicture();
