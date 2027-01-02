import contextlib
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock
from zipfile import ZipFile

from tools import release_github

TOOLS = Path(__file__).resolve().parents[1] / "tools"


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "src").mkdir()
        (self.root / "tools").mkdir()
        shutil.copyfile(TOOLS / "publish_github.py", self.root / "tools" / "publish_github.py")
        (self.root / "Cargo.toml").write_text(
            '[package]\nname = "maa-xxl"\nversion = "0.1.2"\n', encoding="utf-8")
        (self.root / "src" / "resources.rs").write_text(
            'pub const BUILTIN_VERSION: &str = "1.0.0";\npub const RELEASE_VERSION: &str = "1.0.1";\n',
            encoding="utf-8")
        (self.root / ".gitignore").write_text("/完成/\n", encoding="utf-8")
        self.git("init", "-b", "main")
        self.git("config", "user.email", "release-test@example.invalid")
        self.git("config", "user.name", "Release Test")
        self.git("config", "commit.gpgsign", "false")
        self.git("add", "-A")
        self.git("commit", "-m", "fixture")
        self.commit = self.git("rev-parse", "HEAD")
        self.git("update-ref", "refs/remotes/origin/main", self.commit)
        self.complete = self.root / "完成"
        self.complete.mkdir()
        self.package = self.make_package()

    def git(self, *args):
        result = subprocess.run(["git", *args], cwd=self.root, capture_output=True, text=True, encoding="utf-8")
        if result.returncode:
            raise AssertionError(result.stderr)
        return result.stdout.strip()

    def tag(self, name="v0.1.2"):
        self.git("tag", "-a", name, "-m", "release")

    def make_package(self, number=1, program_version="0.1.2", resources_version="1.0.1",
                     readme_commit=None, corrupt_resources=False):
        commit = self.commit
        readme_commit = readme_commit or commit
        exe = b"MZ-fixture-exe"
        resources = io.BytesIO()
        with ZipFile(resources, "w") as archive:
            archive.writestr("VERSION", resources_version)
            archive.writestr("ID", "guild")
            archive.writestr("guild/example.png", b"template")
        resource_bytes = resources.getvalue()
        resource_sha = "0" * 64 if corrupt_resources else hashlib.sha256(resource_bytes).hexdigest()
        program_manifest = json.dumps({
            "kind": "program", "version": program_version, "size": len(exe),
            "sha256": hashlib.sha256(exe).hexdigest(),
        }).encode("utf-8")
        resource_manifest = json.dumps({
            "kind": "resources",
            "packs": [{
                "id": "guild", "name": "公会模板", "version": resources_version,
                "file": "MaaXXL-resources-guild.zip",
                "size": len(resource_bytes), "sha256": resource_sha,
            }],
        }).encode("utf-8")
        readme = f"# MaaXXL\n\n- 源码提交 `{readme_commit}`\n".encode("utf-8")
        name = f"MaaXXL-{number:06d}-20270102-130000-{commit[:12]}.zip"
        path = self.complete / name
        with ZipFile(path, "w") as archive:
            archive.writestr("MaaXXL.exe", exe)
            archive.writestr("resource/MaaXXL-resources-guild.zip", resource_bytes)
            archive.writestr("program.json", program_manifest)
            archive.writestr("resource/resources.json", resource_manifest)
            archive.writestr("README.md", readme)
            archive.writestr("LICENSE", "license")
            archive.writestr("NOTICE", "notice")
            archive.comment = f"MaaXXL/local-package/v1/{name}".encode("ascii")
        return path

    def test_parse_tag_accepts_only_strict_stable_tags(self):
        self.assertEqual(release_github.parse_tag("v0.1.2"), "0.1.2")
        self.assertEqual(release_github.parse_tag("v10.0.0"), "10.0.0")
        for bad in ("0.1.2", "v0.1", "v0.1.2-beta", "v0.1.2+build", "v01.2.3", "v1.2.3.4", "v"):
            with self.subTest(tag=bad), self.assertRaises(ValueError):
                release_github.parse_tag(bad)

    def test_verify_tag_accepts_commit_on_origin_main(self):
        self.tag()
        version, commit, release = release_github.verify_tag(self.root, "v0.1.2")
        self.assertEqual((version, commit, release), ("0.1.2", self.commit, "1.0.1"))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            release_github.check(self.root, "v0.1.2")
        self.assertIn("release v0.1.2", output.getvalue())
        self.assertIn(self.commit, output.getvalue())

    def test_verify_tag_rejects_missing_or_mismatched_tag(self):
        with self.assertRaisesRegex(ValueError, "找不到发布标签"):
            release_github.verify_tag(self.root, "v0.1.2")
        self.tag("v0.1.3")
        with self.assertRaisesRegex(ValueError, "Cargo.toml 版本"):
            release_github.verify_tag(self.root, "v0.1.3")

    def test_verify_tag_requires_head_to_be_tagged_commit(self):
        self.tag()
        (self.root / "note.txt").write_text("next", encoding="utf-8")
        self.git("add", "note.txt")
        self.git("commit", "-m", "next")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        with self.assertRaisesRegex(ValueError, "当前检出的提交"):
            release_github.verify_tag(self.root, "v0.1.2")

    def test_verify_tag_rejects_commit_outside_origin_main(self):
        (self.root / "note.txt").write_text("next", encoding="utf-8")
        self.git("add", "note.txt")
        self.git("commit", "-m", "next")
        self.tag()
        with self.assertRaisesRegex(ValueError, "尚未包含在 origin/main"):
            release_github.verify_tag(self.root, "v0.1.2")

    def test_verify_tag_requires_origin_main_ref(self):
        self.tag()
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        with self.assertRaisesRegex(RuntimeError, "缺少 origin/main"):
            release_github.verify_tag(self.root, "v0.1.2")

    def test_verify_tag_requires_newer_resource_release(self):
        (self.root / "src" / "resources.rs").write_text(
            'pub const BUILTIN_VERSION: &str = "1.0.1";\npub const RELEASE_VERSION: &str = "1.0.1";\n',
            encoding="utf-8")
        self.tag()
        with self.assertRaisesRegex(ValueError, "必须高于内置版本"):
            release_github.verify_tag(self.root, "v0.1.2")

    def test_validate_package_accepts_matching_delivery(self):
        versions = release_github.validate_package(self.package, "0.1.2", self.commit, "1.0.1")
        self.assertEqual(versions, {"program": "0.1.2", "resources": "1.0.1"})

    def test_validate_package_rejects_wrong_program_or_resource_version(self):
        wrong_program = self.make_package(2, program_version="0.1.1")
        with self.assertRaisesRegex(ValueError, "程序版本"):
            release_github.validate_package(wrong_program, "0.1.2", self.commit, "1.0.1")
        wrong_resources = self.make_package(3, resources_version="1.0.0")
        with self.assertRaisesRegex(ValueError, "资源版本"):
            release_github.validate_package(wrong_resources, "0.1.2", self.commit, "1.0.1")

    def test_validate_package_rejects_wrong_commit_or_corrupt_resources(self):
        wrong_commit = self.make_package(2, readme_commit="f" * 40)
        with self.assertRaisesRegex(ValueError, "源码提交"):
            release_github.validate_package(wrong_commit, "0.1.2", self.commit, "1.0.1")
        corrupt = self.make_package(3, corrupt_resources=True)
        with self.assertRaisesRegex(ValueError, "与资源清单不匹配"):
            release_github.validate_package(corrupt, "0.1.2", self.commit, "1.0.1")

    def test_preview_validates_delivery_without_github(self):
        with mock.patch.object(release_github, "publish_versioned_release",
                               side_effect=AssertionError("preview must not publish")), \
             mock.patch.object(release_github.publish_github, "gh",
                               side_effect=AssertionError("preview must not call gh")), \
             mock.patch.object(release_github.publish_github, "release_exists",
                               side_effect=AssertionError("preview must not query releases")):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                release_github.preview(self.root)
        text = output.getvalue()
        self.assertIn(f"preview v0.1.2 commit {self.commit}", text)
        self.assertIn("would publish v0.1.2 MaaXXL-v0.1.2-win-x64.zip", text)
        self.assertIn(f"package {self.package.name}", text)
        self.assertIn("program-stable program v0.1.2", text)
        self.assertIn("resources-stable resources 1 个资源包: MaaXXL-resources-guild.zip v1.0.1", text)

    def test_publish_dry_run_does_not_create_release(self):
        self.tag()
        with mock.patch.object(release_github, "publish_versioned_release",
                               side_effect=AssertionError("dry run must not publish")), \
             mock.patch.object(release_github.publish_github, "gh",
                               side_effect=AssertionError("dry run must not call gh")), \
             mock.patch.object(release_github.publish_github, "release_exists",
                               side_effect=AssertionError("dry run must not query releases")):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                release_github.publish(self.root, "v0.1.2", dry_run=True)
        text = output.getvalue()
        self.assertIn("would publish v0.1.2 MaaXXL-v0.1.2-win-x64.zip", text)
        self.assertIn("resources-stable resources 1 个资源包: MaaXXL-resources-guild.zip v1.0.1", text)

    def test_publish_creates_versioned_release_then_updates_stable_channels(self):
        self.tag()
        events = []

        def exists(tag):
            events.append(("exists", tag))
            return False

        def gh(*args):
            if args[1] == "upload":
                asset = Path(args[3])
                events.append(("gh-upload", args, asset.name, asset.read_bytes()))
            else:
                events.append(("gh-create", args, None))
            return ""

        def stable(*args, **kwargs):
            events.append(("stable", args, kwargs))

        with mock.patch.object(release_github.publish_github, "release_exists", exists), \
             mock.patch.object(release_github.publish_github, "gh", gh), \
             mock.patch.object(release_github, "publish_stable", stable):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                release_github.publish(self.root, "v0.1.2")
        self.assertIn("created v0.1.2 MaaXXL-v0.1.2-win-x64.zip", output.getvalue())
        self.assertEqual([event[0] for event in events],
                         ["exists", "gh-create", "gh-upload", "stable"])
        create_args = events[1][1]
        self.assertEqual(create_args[:3], ("release", "create", "v0.1.2"))
        self.assertIn("--repo", create_args)
        self.assertIn("MaaXXL v0.1.2", create_args)
        self.assertIn(self.commit, " ".join(create_args))
        self.assertNotIn("--clobber", create_args)
        upload_args = events[2][1]
        self.assertEqual(upload_args[:3], ("release", "upload", "v0.1.2"))
        self.assertEqual(events[2][2], "MaaXXL-v0.1.2-win-x64.zip")
        self.assertEqual(events[2][3], self.package.read_bytes())
        self.assertIn("--clobber", upload_args)
        self.assertEqual(events[3][1], (self.root, self.package))
        self.assertEqual(events[3][2], {})

    def test_publish_updates_existing_versioned_release_with_clobber(self):
        self.tag()
        events = []

        with mock.patch.object(release_github.publish_github, "release_exists",
                               lambda tag: events.append(("exists", tag)) or True), \
             mock.patch.object(release_github.publish_github, "gh",
                               lambda *args: events.append(("gh", args)) or ""), \
             mock.patch.object(release_github, "publish_stable",
                               lambda *args, **kwargs: events.append(("stable", args))):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                release_github.publish(self.root, "v0.1.2")
        self.assertIn("updated v0.1.2 MaaXXL-v0.1.2-win-x64.zip", output.getvalue())
        args = events[1][1]
        self.assertEqual(args[:3], ("release", "upload", "v0.1.2"))
        self.assertIn("--clobber", args)
        self.assertEqual(events[2][0], "stable")

    def test_invalid_package_never_publishes_versioned_release(self):
        self.tag()
        wrong_program = self.make_package(2, program_version="0.1.1")
        with mock.patch.object(release_github, "publish_versioned_release",
                               side_effect=AssertionError("invalid package must not publish")), \
             mock.patch.object(release_github.publish_github, "gh",
                               side_effect=AssertionError("invalid package must not call gh")), \
             mock.patch.object(release_github, "publish_stable",
                               side_effect=AssertionError("invalid package must not update stable channels")):
            with self.assertRaisesRegex(ValueError, "程序版本"):
                release_github.publish(self.root, "v0.1.2", wrong_program, dry_run=True)


if __name__ == "__main__":
    unittest.main()
