"""Read-only Android diagnostics and PNG capture for local emulators."""

import os
import re
import subprocess
from dataclasses import dataclass
from io import BytesIO

from PIL import Image


class AdbError(Exception):
    """An actionable failure suitable for display in the connection window."""


@dataclass(frozen=True)
class Device:
    serial: str
    state: str
    model: str = ""
    transport_id: str = ""


@dataclass(frozen=True)
class AndroidVersion:
    api: int
    release: str


MIN_API = 29


def _local_serial(serial: str) -> bool:
    match = re.fullmatch(r"(?:127\.0\.0\.1:|localhost:|\[::1\]:|emulator-)([0-9]{1,5})", serial)
    return bool(match and 1 <= int(match[1]) <= 65535)


class Adb:
    def __init__(self, executable: str = "adb.exe", timeout: float = 15):
        self.executable = executable
        self.timeout = timeout

    def _run(self, *args: str) -> bytes:
        if not self.executable or not os.fspath(self.executable).lower().endswith(".exe"):
            raise AdbError("请先选择可信的 ADB 可执行文件（.exe）。")
        env = os.environ.copy()
        # Inherited SDK overrides must not forward the client to a remote server.
        for key in ("ADB_SERVER_SOCKET", "ANDROID_ADB_SERVER_ADDRESS",
                    "ANDROID_ADB_SERVER_PORT", "ANDROID_SERIAL"):
            env.pop(key, None)
        env["ADB_MDNS_AUTO_CONNECT"] = "0"
        try:
            result = subprocess.run(
                [self.executable, *args], capture_output=True, stdin=subprocess.DEVNULL,
                timeout=self.timeout, env=env,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except subprocess.TimeoutExpired as exc:
            raise AdbError(f"ADB 响应超时（{self.timeout:g} 秒），请检查模拟器并重试。") from exc
        except OSError as exc:
            raise AdbError("无法启动 ADB，请检查文件路径和执行权限。") from exc
        if result.returncode:
            reason = result.stderr.decode("utf-8", "replace").strip().splitlines()
            message = reason[-1][:160] if reason else f"退出码 {result.returncode}"
            raise AdbError(f"ADB 执行失败，刷新设备后重试。{message}")
        return result.stdout

    def _text(self, *args: str) -> str:
        return self._run(*args).decode("utf-8", "replace").strip()

    def devices(self) -> list[Device]:
        listing = self._text("devices", "-l")
        if "List of devices attached" not in listing:
            raise AdbError("无法读取设备列表，请确认选择的是 ADB。")
        devices = []
        for line in listing.splitlines():
            fields = line.split()
            if len(fields) < 2 or not _local_serial(fields[0]):
                continue
            info = dict(field.split(":", 1) for field in fields[2:] if ":" in field)
            devices.append(Device(fields[0], fields[1], info.get("model", ""),
                                  info.get("transport_id", "")))
        return devices

    def connect(self, port: str) -> list[Device]:
        port = str(port).strip()
        if not re.fullmatch(r"[0-9]{1,5}", port) or not 1 <= int(port) <= 65535:
            raise AdbError("请输入 1 到 65535 之间的本机端口号。")
        target = f"127.0.0.1:{int(port)}"
        response = self._text("connect", target)
        # adb connect may exit successfully even when the emulator refuses it.
        if response not in (f"connected to {target}", f"already connected to {target}"):
            raise AdbError(f"未能连接 {target}，请检查 ADB 开关、端口和授权。{response[:120]}")
        devices = self.devices()
        if not any(d.serial == target for d in devices):
            raise AdbError(f"{target} 尚未出现在设备列表中，请稍后刷新。")
        return devices

    def _check_device(self, device: Device) -> None:
        if not isinstance(device, Device) or not _local_serial(device.serial):
            raise AdbError("请从列表中明确选择一个本机模拟器。")
        matches = [d for d in self.devices() if d.serial == device.serial]
        if len(matches) != 1 or (device.transport_id and matches[0].transport_id != device.transport_id):
            raise AdbError("设备已断开或连接已变化，请刷新并重新选择。")
        state = matches[0].state
        if state == "unauthorized":
            raise AdbError("设备未授权，请在模拟器内确认 ADB 调试授权。")
        if state != "device":
            raise AdbError(f"设备离线或未就绪（{state}），请检查模拟器后刷新。")

    def diagnose(self, device: Device) -> AndroidVersion:
        self._check_device(device)
        target = ("-s", device.serial)
        if self._text(*target, "get-state") != "device":
            raise AdbError("设备未就绪，请检查连接和授权后刷新。")
        props = (*target, "shell", "getprop")
        api = self._text(*props, "ro.build.version.sdk")
        if not re.fullmatch(r"[1-9][0-9]{0,2}", api):
            raise AdbError("无法读取 Android API 级别，请等待系统启动后重试。")
        release = self._text(*props, "ro.build.version.release")
        if not release:
            raise AdbError("无法读取 Android 版本，请稍后重试。")
        return AndroidVersion(int(api), release)

    def capture(self, device: Device) -> tuple[AndroidVersion, Image.Image]:
        version = self.diagnose(device)
        if version.api < MIN_API:
            raise AdbError(f"当前 Android {version.release}（API {version.api}）低于游戏要求，"
                           "请换用 Android 10 或更高版本的实例。")
        data = self._run("-s", device.serial, "exec-out", "screencap", "-p")
        if not data.endswith(b"\x00\x00\x00\x00IEND\xaeB\x60\x82"):
            raise AdbError("未收到完整 PNG 截图，请确认设备画面正常后重试。")
        try:
            # verify checks the PNG chunks, load also checks compressed pixels.
            with Image.open(BytesIO(data), formats=["PNG"]) as png:
                if png.width * png.height > 32_000_000 or getattr(png, "is_animated", False):
                    raise AdbError("截图过大或不是单帧 PNG，请降低模拟器分辨率。")
                png.verify()
            with Image.open(BytesIO(data), formats=["PNG"]) as png:
                image = png.convert("RGB")
        except (OSError, SyntaxError, ValueError, Image.DecompressionBombError) as exc:
            raise AdbError("PNG 截图已损坏，无法预览，请重新获取。") from exc
        self._check_device(device)
        return version, image
