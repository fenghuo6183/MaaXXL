"""Validate release tags and publish the tagged delivery to GitHub Releases."""

import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from zipfile import BadZipFile, ZipFile

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))
import publish_github

ROOT = TOOLS.parent
TAG = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
VERSIONED_ASSET = "MaaXXL-v{version}-win-x64.zip"


def parse_tag(tag):
    if not TAG.fullmatch(tag):
        raise ValueError(f"发布标签必须为 vX.Y.Z 正式版本：{tag}")
    return tag[1:]


def version_tuple(value, name):
    match = VERSION.fullmatch(value)
    if not match:
        raise ValueError(f"{name} 必须为 X.Y.Z 正式版本：{value}")
    return tuple(int(part) for part in match.groups())


def git(root, *args):
    result = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or f"git {' '.join(args)} 失败")
    return result.stdout.strip()


def cargo_version(root):
    text = (Path(root) / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"^\[package\]\s*$(.*?)(?=^\[|\Z)", text, re.M | re.S)
    if not package:
        raise ValueError("Cargo.toml 缺少 [package] 段")
    version = re.search(r'^version\s*=\s*"([^"]+)"\s*$', package.group(1), re.M)
    if not version:
        raise ValueError("Cargo.toml 缺少 package.version")
    return version.group(1)


def resource_versions(root):
    text = (Path(root) / "src" / "resources.rs").read_text(encoding="utf-8")

    def constant(name):
        match = re.search(rf'^pub const {name}: &str = "([^"]+)";', text, re.M)
        if not match:
            raise ValueError(f"src/resources.rs 缺少 {name}")
        return match.group(1)

    return constant("BUILTIN_VERSION"), constant("RELEASE_VERSION")


def require_release_resources(root):
    builtin, release = resource_versions(root)
    if version_tuple(release, "RELEASE_VERSION") <= version_tuple(builtin, "BUILTIN_VERSION"):
        raise ValueError(f"资源发布版本 {release} 必须高于内置版本 {builtin}")
    return release


def verify_tag(root, tag):
    version = parse_tag(tag)
    cargo = cargo_version(root)
    version_tuple(cargo, "Cargo.toml 版本")
    if version != cargo:
        raise ValueError(f"发布标签 {tag} 与 Cargo.toml 版本 {cargo} 不一致")
    try:
        commit = git(root, "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}")
    except RuntimeError as error:
        raise ValueError(f"找不到发布标签 {tag}") from error
    head = git(root, "rev-parse", "HEAD")
    if commit != head:
        raise ValueError(f"发布标签 {tag} 指向 {commit}，当前检出的提交是 {head}")
    try:
        git(root, "rev-parse", "--verify", "refs/remotes/origin/main^{commit}")
    except RuntimeError as error:
        raise RuntimeError("缺少 origin/main 引用，请先获取远端 main 分支") from error
    ancestor = subprocess.run(["git", "merge-base", "--is-ancestor", head, "refs/remotes/origin/main"], cwd=root)
    if ancestor.returncode == 1:
        raise ValueError(f"发布提交 {commit} 尚未包含在 origin/main 中")
    if ancestor.returncode:
        raise RuntimeError("无法判断发布提交与 origin/main 的关系")
    return version, commit, require_release_resources(root)


def locate_package(root, package):
    path = Path(package).resolve() if package else publish_github.latest_package(Path(root) / "完成")
    if not path.is_file():
        raise FileNotFoundError(path)
    return path


def validate_package(package, version, commit, resources_version):
    try:
        with tempfile.TemporaryDirectory() as temp, ZipFile(package) as archive:
            if archive.testzip() is not None:
                raise BadZipFile(f"{package.name} 回读校验失败")
            readme = archive.read("README.md").decode("utf-8")
            staged = [publish_github.stage_channel(Path(temp), archive, *channel)
                      for channel in publish_github.CHANNELS]
    except KeyError as error:
        raise ValueError(f"交付包缺少必要文件：{error}") from error
    if f"源码提交 `{commit}`" not in readme:
        raise ValueError(f"交付包 README 的源码提交与发布标签提交 {commit} 不一致")
    found = {kind: versions for _, kind, _title, versions, *_ in staged}
    program = found["program"][0] if len(found["program"]) == 1 else "、".join(found["program"])
    if found["program"] != [version]:
        raise ValueError(f"交付包程序版本 {program} 与发布版本 {version} 不一致")
    resources = sorted(set(found["resources"]))
    if not resources or resources != [resources_version]:
        raise ValueError(
            f"交付包资源版本 {'、'.join(resources) or '缺失'} 与 RELEASE_VERSION {resources_version} 不一致")
    return {"program": version, "resources": resources_version}


def versioned_asset_name(version):
    return VERSIONED_ASSET.format(version=version)


def release_notes(version, commit):
    return (
        f"MaaXXL v{version}（Windows x64）。\n\n"
        f"- 完整解压 `{versioned_asset_name(version)}` 后运行 `MaaXXL.exe`。\n"
        f"- 源码提交 `{commit}`。\n"
        "- 固定稳定通道 `program-stable`、`resources-stable` 同步更新；客户端以各通道清单的 version 为准。\n"
        "- 更新方式见 docs/UPDATES.md。"
    )


def publish_versioned_release(tag, package, version, commit):
    asset = versioned_asset_name(version)
    with tempfile.TemporaryDirectory() as temp:
        path = Path(temp) / asset
        shutil.copyfile(package, path)
        if publish_github.release_exists(tag):
            action = "updated"
        else:
            publish_github.gh(
                "release", "create", tag, "--repo", publish_github.REPO,
                "--title", f"MaaXXL v{version}", "--notes", release_notes(version, commit),
            )
            action = "created"
        publish_github.gh("release", "upload", tag, str(path),
                          "--repo", publish_github.REPO, "--clobber")
        return action


def publish_stable(root, package, dry_run=False):
    script = Path(root) / "tools" / "publish_github.py"
    if not script.is_file():
        raise FileNotFoundError(script)
    command = [sys.executable, "-X", "utf8", "-B", str(script), str(package)]
    if dry_run:
        command.append("--dry-run")
    result = subprocess.run(command, cwd=root, capture_output=True, text=True, encoding="utf-8")
    if result.stdout:
        print(result.stdout, end="")
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or "更新稳定通道失败")


def check(root, tag):
    version, commit, release = verify_tag(root, tag)
    print(f"release {tag} commit {commit} resources v{release}")


def preview(root, package=None):
    version = cargo_version(root)
    version_tuple(version, "Cargo.toml 版本")
    release = require_release_resources(root)
    commit = git(root, "rev-parse", "HEAD")
    path = locate_package(root, package)
    validate_package(path, version, commit, release)
    print(f"preview v{version} commit {commit} resources v{release}")
    print(f"would publish v{version} {versioned_asset_name(version)} from {path.name}")
    publish_stable(root, path, dry_run=True)


def publish(root, tag, package=None, dry_run=False):
    version, commit, release = verify_tag(root, tag)
    path = locate_package(root, package)
    validate_package(path, version, commit, release)
    print(f"release {tag} commit {commit} resources v{release}")
    if dry_run:
        print(f"would publish {tag} {versioned_asset_name(version)} from {path.name}")
        publish_stable(root, path, dry_run=True)
        return
    action = publish_versioned_release(tag, path, version, commit)
    print(f"{action} {tag} {versioned_asset_name(version)}")
    publish_stable(root, path)
    print(f"updated stable channels from {path.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    check_parser = commands.add_parser("check", help="校验发布标签、提交与版本")
    check_parser.add_argument("tag")
    publish_parser = commands.add_parser("publish", help="发布版本化 Release 并更新固定稳定通道")
    publish_parser.add_argument("tag")
    publish_parser.add_argument("--package", type=Path, help="交付 ZIP；省略时使用完成目录中保存序号最新的一包")
    publish_parser.add_argument("--dry-run", action="store_true", help="只校验并显示发布计划，不访问或修改 GitHub")
    preview_parser = commands.add_parser("preview", help="手动验证打包结果，不发布")
    preview_parser.add_argument("--package", type=Path, help="交付 ZIP；省略时使用完成目录中保存序号最新的一包")
    args = parser.parse_args()
    root = Path(ROOT).resolve()
    try:
        if args.command == "check":
            check(root, args.tag)
        elif args.command == "publish":
            publish(root, args.tag, args.package, args.dry_run)
        else:
            preview(root, args.package)
    except (ValueError, RuntimeError, OSError, BadZipFile) as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)


if __name__ == "__main__":
    main()
