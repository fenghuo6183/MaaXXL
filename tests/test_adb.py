import subprocess
import unittest
from io import BytesIO
from unittest.mock import patch

from PIL import Image

from maa_xxl.adb import Adb, AdbError, Device


ADB = r"C:\Program Files\Android\adb.exe"
TARGET = Device("127.0.0.1:5555", "device", "Pixel_5", "3")
OTHER = b"List of devices attached\r\nemulator-5554 device transport_id:2\r\n"
LISTING = OTHER + b"127.0.0.1:5555 device product:sdk model:Pixel_5 transport_id:3\r\n"
DEVICES = ("devices", "-l")
SELECT = ("-s", TARGET.serial)
STATE = (*SELECT, "get-state")
SDK = (*SELECT, "shell", "getprop", "ro.build.version.sdk")
RELEASE = (*SELECT, "shell", "getprop", "ro.build.version.release")
SCREENSHOT = (*SELECT, "exec-out", "screencap", "-p")


def sample_png():
    stream = BytesIO()
    Image.new("RGB", (3, 2), (10, 20, 30)).save(stream, "PNG")
    return stream.getvalue()


class AdbTests(unittest.TestCase):
    def setUp(self):
        process = patch("subprocess.run", side_effect=self.respond)
        self.run = process.start()
        self.addCleanup(process.stop)
        self.adb = Adb(ADB)
        self.commands = []
        self.outputs = {
            DEVICES: LISTING,
            STATE: b"device\r\n",
            SDK: b"33\r\n",
            RELEASE: b"13\r\n",
        }

    def respond(self, argv, **options):
        self.assertFalse(options.get("shell"))
        self.assertEqual(argv[0], ADB)
        self.assertEqual(options.get("timeout"), 15)
        command = tuple(argv[1:])
        self.commands.append(command)
        self.assertIn(command, self.outputs, "Unexpected ADB command")
        return subprocess.CompletedProcess(argv, 0, self.outputs[command], b"")

    def test_devices_only_lists_local_emulators(self):
        self.outputs[DEVICES] = LISTING + (
            b"USB123 device usb:1-1 model:Phone transport_id:1\r\n"
            b"192.168.0.2:5555 device\r\n"
            b"localhost:5556 offline transport_id:4\r\n"
            b"[::1]:5557 unauthorized\r\n"
            b"localhost.example:5555 device\r\n"
            b"127.0.0.1:0 device\r\n"
            b"emulator-65536 device\r\n"
            b"emulator-5554x device\r\n"
        )
        self.assertCountEqual(
            self.adb.devices(),
            [
                Device("emulator-5554", "device", "", "2"),
                TARGET,
                Device("localhost:5556", "offline", "", "4"),
                Device("[::1]:5557", "unauthorized"),
            ],
        )

    def test_connect_rechecks_target_even_when_adb_exits_successfully(self):
        connect = ("connect", TARGET.serial)
        self.outputs[connect] = b"connected to 127.0.0.1:5555\r\n"
        self.assertIn(TARGET, self.adb.connect("5555"))
        self.assertEqual(self.commands, [connect, DEVICES])

        self.outputs[DEVICES] = OTHER
        with self.assertRaises(AdbError):
            self.adb.connect("5555")

    def test_connect_refused_with_exit_code_zero(self):
        self.outputs[("connect", TARGET.serial)] = b"failed to connect to 127.0.0.1:5555\n"
        with self.assertRaises(AdbError):
            self.adb.connect("5555")

    def test_invalid_port_never_starts_adb(self):
        for port in ("", "0", "-1", "+1", "65536", "1.0", "localhost:5555", "5x"):
            with self.subTest(port=port), self.assertRaises(AdbError):
                self.adb.connect(port)
        self.run.assert_not_called()

    def test_process_failures_are_reported_as_adb_errors(self):
        for error in (FileNotFoundError(ADB), subprocess.TimeoutExpired(ADB, 15)):
            self.run.side_effect = error
            with self.subTest(error=error), self.assertRaises(AdbError):
                self.adb.devices()

    def test_nonzero_exit_code_rejects_even_parseable_output(self):
        self.run.side_effect = None
        self.run.return_value = subprocess.CompletedProcess([], 1, LISTING, b"ADB failed")
        with self.assertRaises(AdbError):
            self.adb.devices()

    def test_diagnosis_requires_an_explicit_local_device(self):
        for device in (None, Device("192.168.0.2:5555", "device")):
            with self.subTest(device=device), self.assertRaises(AdbError):
                self.adb.diagnose(device)
        self.run.assert_not_called()

    def test_capture_does_not_follow_a_missing_or_replaced_device(self):
        for listing in (OTHER, LISTING.replace(b"transport_id:3", b"transport_id:7")):
            self.commands.clear()
            self.outputs[DEVICES] = listing
            with self.subTest(listing=listing):
                with self.assertRaises(AdbError):
                    self.adb.capture(TARGET)
                self.assertEqual(self.commands, [DEVICES])

    def test_unready_devices_stop_before_reading_properties(self):
        for state in (b"offline", b"unauthorized"):
            self.commands.clear()
            self.outputs[DEVICES] = LISTING.replace(b"device product:", state + b" product:")
            with self.subTest(state=state):
                with self.assertRaises(AdbError):
                    self.adb.capture(TARGET)
                self.assertEqual(self.commands, [DEVICES])

    def test_state_can_change_after_listing(self):
        self.outputs[STATE] = b"offline\n"
        with self.assertRaises(AdbError):
            self.adb.diagnose(TARGET)
        self.assertEqual(self.commands, [DEVICES, STATE])

    def test_invalid_android_version_is_reported(self):
        for api, release in ((b"unknown", b"13"), (b"33", b"\n")):
            self.outputs.update({SDK: api, RELEASE: release})
            with self.subTest(api=api, release=release), self.assertRaises(AdbError):
                self.adb.diagnose(TARGET)

    def test_android_9_can_be_diagnosed_but_not_captured(self):
        self.outputs.update({SDK: b"28\n", RELEASE: b"9\n"})
        version = self.adb.diagnose(TARGET)
        self.assertEqual((version.api, version.release), (28, "9"))
        with self.assertRaises(AdbError):
            self.adb.capture(TARGET)
        self.assertNotIn(SCREENSHOT, self.commands)

    def test_capture_only_reads_the_selected_device(self):
        self.outputs.update({SDK: b"29\n", RELEASE: b"10\n", SCREENSHOT: sample_png()})
        version, image = self.adb.capture(TARGET)
        self.assertEqual(self.commands, [DEVICES, STATE, SDK, RELEASE, SCREENSHOT, DEVICES])
        self.assertEqual((version.api, version.release), (29, "10"))
        self.assertIsInstance(image, Image.Image)
        self.assertEqual(image.size, (3, 2))
        self.assertEqual(image.getpixel((2, 1))[:3], (10, 20, 30))

    def test_capture_discards_frame_if_device_changes_during_capture(self):
        def replace_device(argv, **options):
            if tuple(argv[1:]) == SCREENSHOT:
                self.outputs[DEVICES] = LISTING.replace(b"transport_id:3", b"transport_id:7")
            return self.respond(argv, **options)

        self.run.side_effect = replace_device
        self.outputs[SCREENSHOT] = sample_png()
        with self.assertRaises(AdbError):
            self.adb.capture(TARGET)
        self.assertIn(SCREENSHOT, self.commands)

    def test_capture_rejects_invalid_or_truncated_png(self):
        png = sample_png()
        corrupt = bytearray(png)
        corrupt[corrupt.index(b"IDAT") + 4] ^= 1
        for data in (b"error: display unavailable", png[:-12], bytes(corrupt)):
            self.outputs[SCREENSHOT] = data
            with self.subTest(data=data), self.assertRaises(AdbError):
                self.adb.capture(TARGET)
