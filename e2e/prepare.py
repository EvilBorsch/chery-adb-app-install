"""Готовит эмулятор ГУ к e2e: ставит заглушку Bluetooth системным приложением, отбирает у лаунчера
Device Owner и все права и ждёт, пока Bluetooth включится. Меняет только эмулятор из E2E_SERIAL.

Нужны E2E_SERIAL, ANDROID_SDK_ROOT и JDK 17 в PATH. Подробности — в README.md.
"""
import os
import re
import shutil
import subprocess
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
STUB = ROOT / "bluetooth-stub"
BUILD = ROOT / "build"
SDK = Path(os.environ["ANDROID_SDK_ROOT"])
SERIAL = os.environ["E2E_SERIAL"]
ADB = os.environ.get("E2E_ADB", "adb")
ANDROID_JAR = SDK / "platforms" / "android-30" / "android.jar"
BUILD_TOOLS = max((SDK / "build-tools").iterdir())
# Каталог в /system/app, который не нужен для проверки: поверх него монтируется tmpfs с заглушкой.
SYSTEM_DIR = "/system/app/Traceur"
LAUNCHER = "com.tenet.launcher"
ADMIN = f"{LAUNCHER}/.install.TenetDeviceAdminReceiver"
LISTENER = f"{LAUNCHER}/{LAUNCHER}.car.ClusterMediaListenerService"


def run(*command):
    return subprocess.run([str(part) for part in command], check=True, capture_output=True,
                          text=True, encoding="utf-8", errors="replace").stdout


def shell(command):
    return run(ADB, "-s", SERIAL, "shell", command)


def wait_until(description, condition, timeout=90):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if condition():
                return
        except subprocess.CalledProcessError:
            pass  # adb и framework перезапускаются
        time.sleep(1)
    raise SystemExit(f"Не дождались: {description}")


def restart_adbd(mode):
    run(ADB, "-s", SERIAL, mode)
    uid = "uid=0" if mode == "root" else "uid=2000"
    wait_until(f"adb {mode}", lambda: uid in shell("id"), timeout=30)


def build_stub(apk):
    shutil.rmtree(BUILD, ignore_errors=True)
    stubs, classes, dex = (BUILD / name for name in ("stubs", "classes", "dex"))
    for directory in (stubs, classes, dex):
        directory.mkdir(parents=True)

    javac = ["javac", "--release", "8", "-encoding", "UTF-8", "-cp"]
    run(*javac, ANDROID_JAR, "-d", stubs, *(STUB / "stubs").rglob("*.java"))
    run(*javac, os.pathsep.join([str(stubs), str(ANDROID_JAR)]), "-d", classes,
        *(STUB / "src").rglob("*.java"))
    run("java", "-cp", BUILD_TOOLS / "lib" / "d8.jar", "com.android.tools.r8.D8", "--min-api", "30",
        "--lib", ANDROID_JAR, "--classpath", stubs, "--output", dex, *classes.rglob("*.class"))

    unsigned, resources, keystore = BUILD / "unsigned.apk", BUILD / "res.zip", BUILD / "stub.jks"
    run(BUILD_TOOLS / "aapt2", "compile", "--dir", STUB / "res", "-o", resources)
    run(BUILD_TOOLS / "aapt2", "link", "-o", unsigned, "-I", ANDROID_JAR, "--manifest",
        STUB / "AndroidManifest.xml", resources)
    with zipfile.ZipFile(unsigned, "a") as archive:
        archive.write(dex / "classes.dex", "classes.dex")
    run("keytool", "-genkeypair", "-keystore", keystore, "-storepass", "android", "-alias", "stub",
        "-keyalg", "RSA", "-keysize", "2048", "-dname", "CN=Bluetooth stub")
    run("java", "-jar", BUILD_TOOLS / "lib" / "apksigner.jar", "sign", "--ks", keystore,
        "--ks-pass", "pass:android", "--out", apk, unsigned)


def install_stub(apk):
    shell(f"mountpoint -q {SYSTEM_DIR} || mount -t tmpfs tmpfs {SYSTEM_DIR}")
    run(ADB, "-s", SERIAL, "push", apk, f"{SYSTEM_DIR}/Traceur.apk")
    shell(f"chmod 755 {SYSTEM_DIR}; chmod 644 {SYSTEM_DIR}/Traceur.apk; "
          f"chcon -R u:object_r:system_file:s0 {SYSTEM_DIR}")
    # Заглушка подписана не платформенным ключом, а IBluetooth — скрытый API.
    shell("settings put global hidden_api_policy 1; settings put global bluetooth_on 1")
    # Системные приложения Android находит только при запуске framework.
    shell("stop; setprop sys.boot_completed 0; start")
    wait_until("загрузку Android", lambda: shell("getprop sys.boot_completed").strip() == "1")


def take_rights_away():
    """Лаунчер остаётся таким, каким его ставит файловый менеджер: без единого выданного права."""
    package = shell(f"dumpsys package {LAUNCHER}")
    runtime = re.findall(r"(\S+): granted=true, flags=", package)
    for permission in {*runtime, "android.permission.WRITE_SECURE_SETTINGS", "android.permission.READ_LOGS"}:
        shell(f"pm revoke {LAUNCHER} {permission}")
    shell(f"cmd appops reset {LAUNCHER}; cmd notification disallow_listener {LISTENER}")


def bluetooth_is_on():
    return "enabled: true" in shell("dumpsys bluetooth_manager")


def main():
    apk = BUILD / "bluetooth-stub.apk"
    if not apk.exists():
        build_stub(apk)
    restart_adbd("root")
    if "Device Owner:" in shell("dumpsys device_policy"):
        shell(f"am broadcast -f 0x01000020 -a {LAUNCHER}.DEBUG_CLEAR_DEVICE_OWNER -n {ADMIN}")
        wait_until("снятие Device Owner", lambda: "Device Owner:" not in shell("dumpsys device_policy"))
    if "package:com.android.bluetooth\n" not in shell("pm list packages com.android.bluetooth"):
        install_stub(apk)
    else:
        # Неудачный прошлый прогон мог оставить Bluetooth выключенным; у root право включить его есть.
        shell("svc bluetooth enable")
    wait_until("включение Bluetooth", bluetooth_is_on)
    take_rights_away()
    # На ГУ adb работает от shell, а не от root — от этого зависит, какие команды доступны.
    restart_adbd("unroot")
    print("Эмулятор готов: Bluetooth включён, телефон подключён, у лаунчера нет ни прав, ни Device Owner")


if __name__ == "__main__":
    main()
