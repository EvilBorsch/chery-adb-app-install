//! Выдача Device Owner на настоящей прошивке ГУ в эмуляторе. Подготовка и запуск — в README.md.

use crate::{
    apply_device_owner_inner, current_device_owner, is_bluetooth_on, run_adb_checked,
    transport::AdbTarget, WorkLog, LAUNCHER_PACKAGE,
};
use std::env;

#[test]
fn bluetooth_works_again_after_device_owner_grant() {
    let adb = AdbTarget {
        path: env::var("E2E_ADB").unwrap_or_else(|_| "adb".to_string()).into(),
        serial: env::var("E2E_SERIAL").expect("задайте E2E_SERIAL — эмулятор из prepare.py"),
    };
    assert_eq!(current_device_owner(&adb).unwrap(), None, "сначала запустите prepare.py");
    assert!(is_bluetooth_on(&adb).unwrap(), "сначала запустите prepare.py");

    let mut log = WorkLog::new();
    let enabled = apply_device_owner_inner(&adb, LAUNCHER_PACKAGE, &mut log).unwrap();
    for step in &log.steps {
        println!("[{}] {}", step.level, step.message);
    }

    assert!(enabled);
    assert_eq!(current_device_owner(&adb).unwrap().as_deref(), Some(LAUNCHER_PACKAGE));
    assert!(is_bluetooth_on(&adb).unwrap());
    let shell = |command: &str| run_adb_checked(&adb, ["shell", command]).unwrap().stdout;
    assert_eq!(shell("settings get global airplane_mode_on").trim(), "0");
    assert_eq!(shell("pm list packages -d com.android.bluetooth").trim(), "");
    assert!(shell("dumpsys account").contains("type=com.android.bluetooth.pbapsink}"));
}
