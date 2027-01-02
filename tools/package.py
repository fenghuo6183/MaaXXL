"""Build MaaXXL and keep the three most recent local delivery ZIPs."""

from contextlib import contextmanager
from datetime import datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = re.compile(r"MaaXXL-([0-9]{6,})-[0-9]{8}-[0-9]{6}-[0-9a-f]{12}\.zip")
PACK_FILE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}\.zip")
PACK_ID = re.compile(r"[a-z0-9][a-z0-9_-]{0,31}")
MAX_RESOURCE_BYTES = 16 * 1024 * 1024
KEEP = 3


@contextmanager
def delivery_lock(project):
    # All Git worktrees share this lock. Closing the handle releases it on exit.
    build = project / "build"
    build.mkdir(exist_ok=True)
    with (build / "MaaXXL-package.lock").open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def marker(name):
    return f"MaaXXL/local-package/v1/{name}".encode("ascii")


def package_number(path):
    match = PACKAGE.fullmatch(path.name)
    if not match or path.is_symlink() or not path.is_file():
        return 0
    try:
        with ZipFile(path) as archive:
            if archive.comment == marker(path.name):
                return int(match[1])
    except BadZipFile:
        pass
    return 0


def resource_pack_files(channels, manifest):
    """Validate the multi-pack resources manifest and return {file_name: bytes}."""
    if manifest.get("kind") != "resources":
        raise ValueError("资源清单类型不正确，保留旧包")
    packs = manifest.get("packs")
    if not isinstance(packs, list) or not 1 <= len(packs) <= 16:
        raise ValueError("资源清单的包列表为空或超出数量上限，保留旧包")
    files = {}
    ids = set()
    for pack in packs:
        if not isinstance(pack, dict):
            raise ValueError("资源清单项格式错误，保留旧包")
        pack_id = pack.get("id")
        name = pack.get("name")
        version = pack.get("version")
        file = pack.get("file")
        size = pack.get("size")
        digest = pack.get("sha256")
        if (not isinstance(pack_id, str) or not PACK_ID.fullmatch(pack_id)
                or pack_id in ids):
            raise ValueError("资源包标识无效或重复，保留旧包")
        ids.add(pack_id)
        if (not isinstance(name, str) or not 1 <= len(name) <= 40
                or name != name.strip() or any(ord(c) < 32 or ord(c) == 127 for c in name)):
            raise ValueError("资源包名称无效，保留旧包")
        if not isinstance(file, str) or not PACK_FILE.fullmatch(file) or file.startswith('.') or '..' in file:
            raise ValueError("资源包文件名无效，保留旧包")
        if file in files:
            raise ValueError("资源包文件名重复，保留旧包")
        if (not isinstance(version, str)
                or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)):
            raise ValueError("资源包版本号不是正式版本，保留旧包")
        if (not isinstance(size, int) or isinstance(size, bool)
                or not 1 <= size <= MAX_RESOURCE_BYTES
                or not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest)):
            raise ValueError("资源包大小或摘要无效，保留旧包")
        data = (channels / file).read_bytes()
        if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"{file} 与资源清单不匹配，保留旧包")
        try:
            with ZipFile(io.BytesIO(data)) as archive:
                names = archive.namelist()
                if (archive.testzip() is not None or len(names) < 3
                        or "VERSION" not in names or "ID" not in names
                        or archive.read("VERSION").decode("utf-8") != version
                        or archive.read("ID").decode("utf-8") != pack_id
                        or any(not entry.startswith(pack_id + "/") or entry.endswith("/")
                               for entry in names if entry not in ("VERSION", "ID"))):
                    raise ValueError(f"{file} 资源包校验失败，保留旧包")
        except BadZipFile as error:
            raise ValueError(f"{file} 资源包校验失败，保留旧包") from error
        files[file] = data
    return files


def save_package(project, executable, revision, channels):
    binary = executable.read_bytes()
    if not binary.startswith(b"MZ"):
        raise ValueError("缺少有效的 Windows 程序，保留旧包")
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("无效的源码提交号")
    digest = hashlib.sha256(binary).hexdigest()
    files = {"MaaXXL.exe": binary}
    program_bytes = (channels / "program.json").read_bytes()
    program = json.loads(program_bytes)
    if (program.get("kind") != "program" or program.get("size") != len(binary)
            or program.get("sha256") != digest or set(program) != {"kind", "version", "size", "sha256"}):
        raise ValueError("program.json 与 MaaXXL.exe 不匹配，保留旧包")
    files["program.json"] = program_bytes
    resources_bytes = (channels / "resources.json").read_bytes()
    resources = json.loads(resources_bytes)
    pack_files = resource_pack_files(channels, resources)
    files["resource/resources.json"] = resources_bytes
    files.update({f"resource/{name}": data for name, data in pack_files.items()})
    versions = sorted({pack["version"] for pack in resources["packs"]})
    version_text = "、".join(f"v{version}" for version in versions)
    pack_count = len(resources["packs"])
    notes = f"""# MaaXXL · Windows x64

完整解压外层 ZIP，双击 MaaXXL.exe。程序内置识别模板，无需安装同版本资源。
目录说明：
- resource/：资源清单 resources.json 与 {pack_count} 个分类资源包（{version_text}），请保留在同一目录原样。
- config/：程序设置（首次运行后生成）。
- data/：更新数据，下载与暂存文件保存在 data/updates/。
- cache/：预留缓存目录，当前版本运行缓存保存在内存中。
- logs/：运行日志 MaaXXL.log。

program.json 对应 MaaXXL.exe。仅在有更高版本时通过「设置 → 更新」选择对应本地包：
程序更新选择根目录 MaaXXL.exe，资源更新选择 resource/ 下任一资源包。
程序启动后会在后台检查资源渠道更新；主程序下载仍由手动确认。
如需回退，请退出程序，再解压并运行保留的上一版。
解压后的文件夹布局会使用旁边的 config/、data/、logs/ 保存本机设置与更新；未使用文件夹布局时沿用本机用户数据目录。

- 源码提交 `{revision}`
- MaaXXL.exe SHA-256 `{digest}`
- 项目来源及许可见 NOTICE 和 LICENSE。游戏素材版权归原权利方所有。
"""
    files.update({
        "config/README.txt": "程序设置目录。\n运行后在此保存 auto-detect.txt、wallpaper.txt、ui-transparency.txt、device-profiles.json。\n".encode("utf-8"),
        "data/README.txt": "程序数据目录。\n更新文件保存在 data/updates/：程序版本在 versions/，资源包在 packs/。\n".encode("utf-8"),
        "cache/README.txt": "缓存目录（预留）。\n当前版本运行缓存保存在内存中，不在此目录写入临时文件。\n".encode("utf-8"),
        "logs/README.txt": "日志目录。\n运行日志保存在 MaaXXL.log。\n".encode("utf-8"),
    })
    files.update({
        "README.md": notes.encode("utf-8"),
        "LICENSE": (ROOT / "LICENSE").read_bytes(),
        "NOTICE": (ROOT / "NOTICE").read_bytes(),
    })
    with delivery_lock(project):
        return publish(project / "完成", revision, files)


def publish(output, revision, files):
    output.mkdir(exist_ok=True)
    if output.resolve() != output.parent.resolve() / output.name:
        raise ValueError("完成目录被重定向，已停止写入和清理")
    previous = sorted((n, path) for path in output.iterdir() if (n := package_number(path)))
    number = previous[-1][0] + 1 if previous else 1
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    final = output / f"MaaXXL-{number:06d}-{stamp}-{revision[:12]}.zip"
    if final.exists() or final.is_symlink():
        raise FileExistsError(final)
    with tempfile.NamedTemporaryFile(dir=output, delete=False, suffix=".tmp") as temp:
        pending = Path(temp.name)
    try:
        with ZipFile(pending, "w", ZIP_DEFLATED) as archive:
            archive.comment = marker(final.name)
            for name, data in files.items():
                archive.writestr(name, data)
        with ZipFile(pending) as archive:
            if archive.comment != marker(final.name) or any(
                archive.read(name) != data for name, data in files.items()
            ):
                raise BadZipFile("新包回读校验失败")
        pending.rename(final)
    finally:
        pending.unlink(missing_ok=True)

    excess = max(0, len(previous) + 1 - KEEP)
    for n, old in previous[:excess]:
        if package_number(old) == n:
            old.unlink()
    return final


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, encoding="utf-8").strip()


def clean_revision():
    if git("status", "--porcelain"):
        raise RuntimeError("请从已提交、工作区干净的交付版本打包")
    return git("rev-parse", "HEAD")


def build():
    # Use the actual Cargo artifact even if CARGO_BUILD_TARGET is configured.
    result = subprocess.run(
        ["cargo", "build", "--release", "--locked", "--offline", "--bin", "maa-xxl",
         "--example", "update_package",
         "--target-dir", str(ROOT / "target"), "--message-format=json-render-diagnostics"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    artifacts = {}
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-artifact" and message.get("executable"):
            artifacts[message["target"]["name"]] = Path(message["executable"])
    return artifacts["maa-xxl"], artifacts["update_package"]


def main():
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    if common.name != ".git" or not common.is_dir():
        raise RuntimeError("无法确认项目根目录")
    revision = clean_revision()
    executable, generator = build()
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder:
        channels = Path(folder)
        subprocess.run([generator, "program", channels, executable], check=True)
        subprocess.run([generator, "resources", channels], check=True)
        if clean_revision() != revision:
            raise RuntimeError("构建期间版本已更换，保留旧包")
        final = save_package(common.parent, channels / "MaaXXL.exe", revision, channels)
    print(final)
    print("ZIP SHA-256", hashlib.sha256(final.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
