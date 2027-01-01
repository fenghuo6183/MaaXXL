"""Build MaaXXL and keep the three most recent local delivery ZIPs."""

from contextlib import contextmanager
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = re.compile(r"MaaXXL-([0-9]{6,})-[0-9]{8}-[0-9]{6}-[0-9a-f]{12}\.zip")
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


def save_package(project, executable, revision, channels):
    binary = executable.read_bytes()
    if not binary.startswith(b"MZ"):
        raise ValueError("缺少有效的 Windows 程序，保留旧包")
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("无效的源码提交号")
    digest = hashlib.sha256(binary).hexdigest()
    files = {"MaaXXL.exe": binary, "MaaXXL-resources.zip": (channels / "MaaXXL-resources.zip").read_bytes()}
    for kind, name in (("program", "MaaXXL.exe"), ("resources", "MaaXXL-resources.zip")):
        index = f"{kind}.json"
        files[index] = (channels / index).read_bytes()
        manifest = json.loads(files[index])
        if (manifest["kind"] != kind or manifest["size"] != len(files[name])
                or manifest["sha256"] != hashlib.sha256(files[name]).hexdigest()):
            raise ValueError(f"{name} 与更新清单不匹配，保留旧包")
    with ZipFile(channels / "MaaXXL-resources.zip") as resources:
        version = resources.read("VERSION").decode("utf-8")
        if (version != json.loads(files["resources.json"])["version"]
                or len(resources.namelist()) < 2 or resources.testzip() is not None):
            raise BadZipFile("资源包校验失败")
    notes = f"""# MaaXXL · Windows x64

完整解压外层 ZIP，双击 MaaXXL.exe。程序内置识别模板，无需安装同版本资源。
MaaXXL-resources.zip 是配套资源包（v{version}），请与 resources.json 放在一起并保留原样。
program.json 对应 MaaXXL.exe。仅在有更高版本时通过「设置 → 更新」选择对应本地包。
如需回退，请退出程序，再解压并运行保留的上一版。各版本共用本机用户设置。

- 源码提交 `{revision}`
- MaaXXL.exe SHA-256 `{digest}`
- 项目来源及许可见 NOTICE 和 LICENSE。游戏素材版权归原权利方所有。
"""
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
