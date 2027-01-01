//! Кнопка «Выдать Device Owner для Tenet Launcher» на настоящей прошивке ГУ в эмуляторе.
//! Подготовка и запуск — в README.md.

use crate::{
    current_device_owner, grant_launcher_owner, is_bluetooth_on, run_adb_checked,
    transport::AdbTarget, LAUNCHER_PACKAGE,
};
use std::{env, thread::sleep, time::Duration};

#[test]
fn launcher_gets_everything_and_bluetooth_works_again() {
    let adb = AdbTarget {
        path: env::var("E2E_ADB").unwrap_or_else(|_| "adb".to_string()).into(),
        serial: env::var("E2E_SERIAL").expect("задайте E2E_SERIAL — эмулятор из prepare.py"),
    };
    assert_eq!(current_device_owner(&adb).unwrap(), None, "сначала запустите prepare.py");
    assert!(is_bluetooth_on(&adb).unwrap(), "сначала запустите prepare.py");

    let shell = |command: &str| run_adb_checked(&adb, ["shell", command]).unwrap().stdout;
    let permissions = || shell("dumpsys package com.tenet.launcher");
    assert!(permissions().contains("RECORD_AUDIO: granted=false"), "сначала запустите prepare.py");

    let result = grant_launcher_owner(&adb).unwrap();
    for step in &result.steps {
        println!("[{}] {}", step.level, step.message);
    }

    assert!(result.enabled);
    assert_eq!(current_device_owner(&adb).unwrap().as_deref(), Some(LAUNCHER_PACKAGE));
    assert!(is_bluetooth_on(&adb).unwrap());
    assert_eq!(shell("settings get global airplane_mode_on").trim(), "0");
    assert_eq!(shell("pm list packages -d com.android.bluetooth").trim(), "");
    assert!(shell("dumpsys account").contains("type=com.android.bluetooth.pbapsink}"));

    let package = permissions();
    let refused: Vec<&str> = package.lines().filter(|line| line.contains("granted=false")).collect();
    assert!(refused.is_empty(), "{refused:#?}");
    for permission in ["RECORD_AUDIO", "ACCESS_FINE_LOCATION", "WRITE_SECURE_SETTINGS", "READ_LOGS"] {
        assert!(package.contains(&format!("android.permission.{permission}: granted=true")), "{permission}");
    }
    let ops = shell("appops get com.tenet.launcher");
    for op in [
        "SYSTEM_ALERT_WINDOW",
        "WRITE_SETTINGS",
        "REQUEST_INSTALL_PACKAGES",
        "MANAGE_EXTERNAL_STORAGE",
        "GET_USAGE_STATS",
        "MOCK_LOCATION",
        "ACTIVATE_VPN",
    ] {
        assert!(ops.contains(&format!("{op}: allow")), "{op}: {ops}");
    }

    // Android не только разрешил, но и подключил службу перезапущенного лаунчера
    let connected = || {
        shell("dumpsys notification")
            .lines()
            .skip_while(|line| !line.contains("Live notification listeners"))
            .take_while(|line| !line.contains("Snoozed notification listeners"))
            .any(|line| line.contains("com.tenet.launcher.car.ClusterMediaListenerService"))
    };
    assert!(
        (0..30).any(|_| connected() || {
            sleep(Duration::from_secs(1));
            false
        }),
        "лаунчер не подключился к уведомлениям"
    );
}
