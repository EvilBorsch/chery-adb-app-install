//! Выдача Device Owner на ГУ, где аккаунты мешают `dpm`. Ответы команд сняты с прошивки Tenet T8.

use super::*;
use std::sync::{Arc, Mutex};

const ADMIN: &str = "com.tenet.launcher/.install.TenetDeviceAdminReceiver";
const BLUETOOTH: &str = "com.android.bluetooth";
const NAVI: &str = "ru.yandex.yandexnavi";

struct Car {
    /// Пакеты с аккаунтами, которые мешают назначить Device Owner.
    account_packages: Vec<&'static str>,
    disabled_packages: Vec<String>,
    bluetooth_on: bool,
    /// Служба Bluetooth поднимается, когда её просят включиться.
    bluetooth_starts: bool,
    dpm_works: bool,
    device_owner: bool,
    commands: Vec<String>,
}

impl Car {
    fn with_accounts(account_packages: &[&'static str]) -> Self {
        Self {
            account_packages: account_packages.to_vec(),
            disabled_packages: Vec::new(),
            bluetooth_on: true,
            bluetooth_starts: true,
            dpm_works: true,
            device_owner: false,
            commands: Vec::new(),
        }
    }

    /// Возвращает код завершения, stdout и stderr команды.
    fn shell(&mut self, command: &str) -> (i32, String, String) {
        self.commands.push(command.to_string());
        let ok = |stdout: &str| (0, stdout.to_string(), String::new());

        if let Some(package) = command.strip_prefix("pm disable-user --user 0 ") {
            self.disabled_packages.push(package.to_string());
            self.bluetooth_on &= package != BLUETOOTH;
            return ok(&format!("Package {package} new state: disabled-user\n"));
        }
        if let Some(package) = command.strip_prefix("pm enable ") {
            self.disabled_packages.retain(|disabled| disabled != package);
            return ok(&format!("Package {package} new state: enabled\n"));
        }

        match command {
            "dumpsys device_policy" if self.device_owner => ok(
                "Current Device Policy Manager state:\n  Device Owner: \n    \
                 admin=ComponentInfo{com.tenet.launcher/com.tenet.launcher.install.TenetDeviceAdminReceiver}\n    \
                 name=\n    package=com.tenet.launcher\n    isOrganizationOwnedDevice=true\n    User ID: 0\n",
            ),
            "dumpsys device_policy" => ok(
                "Current Device Policy Manager state:\n\n  Enabled Device Admins (User 0, provisioningState: 0):\n",
            ),
            "cmd package query-receivers -a android.app.action.DEVICE_ADMIN_ENABLED com.tenet.launcher" => ok(
                "1 receivers found:\n  Receiver #0:\n    ActivityInfo:\n      \
                 name=com.tenet.launcher.install.TenetDeviceAdminReceiver\n      packageName=com.tenet.launcher\n",
            ),
            "dumpsys package com.tenet.launcher" => ok(&format!(
                "      android.app.action.DEVICE_ADMIN_ENABLED:\n        2fed181 {ADMIN} filter 51ab226\n          \
                 Action: \"android.app.action.DEVICE_ADMIN_ENABLED\"\n",
            )),
            "dumpsys account" => ok(&self.dumpsys_account()),
            "dumpsys bluetooth_manager" => ok(&format!(
                "Bluetooth Status\n  enabled: {}\n  state: {}\n  address: 02:00:00:00:00:01\n  name: Tenet T8\n",
                self.bluetooth_on,
                if self.bluetooth_on { "ON" } else { "OFF" },
            )),
            _ if command == format!("dpm set-device-owner {ADMIN}") => self.set_device_owner(),
            // У shell в прошивке ГУ нет BLUETOOTH_ADMIN: svc падает с SecurityException, которое
            // видно только в logcat.
            "svc bluetooth enable" | "svc bluetooth disable" => (137, String::new(), String::new()),
            "settings delete global airplane_mode_on" => {
                self.airplane_mode_setting_changed();
                ok("Deleted 1 rows\n")
            }
            "settings put global airplane_mode_on 0" => {
                self.airplane_mode_setting_changed();
                ok("")
            }
            _ => panic!("неожиданная команда: {command}"),
        }
    }

    /// Настройка поменялась, а режим полёта выключен — BluetoothManagerService включает Bluetooth.
    fn airplane_mode_setting_changed(&mut self) {
        let package_enabled = !self.disabled_packages.iter().any(|package| package == BLUETOOTH);
        self.bluetooth_on |= self.bluetooth_starts && package_enabled;
    }

    /// Аккаунт остаётся в списке и у выключенного пакета, пропадает только его аутентификатор.
    fn dumpsys_account(&self) -> String {
        let mut accounts = String::new();
        let mut authenticators = String::new();
        for &package in &self.account_packages {
            let (name, account_type, service) = match package {
                BLUETOOTH => (
                    "AA:BB:CC:DD:EE:FF",
                    "com.android.bluetooth.pbapsink",
                    "com.android.bluetooth.pbapclient.PbapClientAccountAuthenticatorService",
                ),
                _ => (
                    "user@ya.ru",
                    "com.tenet.ypassport",
                    "com.yandex.passport.internal.core.auth.AuthenticationService",
                ),
            };
            accounts += &format!("    Account {{name={name}, type={account_type}}}\n");
            if !self.disabled_packages.iter().any(|disabled| disabled == package) {
                authenticators += &format!(
                    "    ServiceInfo: AuthenticatorDescription {{type={account_type}}}, \
                     ComponentInfo{{{package}/{service}}}, uid 10041\n"
                );
            }
        }
        format!(
            "User UserInfo{{0:Driver:c13}}:\n  Accounts: {}\n{accounts}\n  RegisteredServicesCache:\n{authenticators}",
            self.account_packages.len()
        )
    }

    fn set_device_owner(&mut self) -> (i32, String, String) {
        let accounts_visible = self
            .account_packages
            .iter()
            .any(|package| !self.disabled_packages.iter().any(|disabled| disabled == package));
        if accounts_visible {
            return (
                1,
                String::new(),
                "java.lang.IllegalStateException: Not allowed to set the device owner because there are \
                 already some accounts on the device\n"
                    .to_string(),
            );
        }
        if !self.dpm_works {
            return (
                1,
                String::new(),
                "java.lang.IllegalStateException: Not allowed to set the device owner because there are \
                 already several users on the device\n"
                    .to_string(),
            );
        }
        self.device_owner = true;
        (
            0,
            "Success: Device owner set to package ComponentInfo{com.tenet.launcher/com.tenet.launcher.install.TenetDeviceAdminReceiver}\n"
                .to_string(),
            String::new(),
        )
    }
}

/// Выдаёт Device Owner лаунчеру и возвращает результат, ГУ после выдачи и предупреждения журнала.
fn grant(car: Car) -> (bool, Car, Vec<String>) {
    let car = Arc::new(Mutex::new(car));
    let mut head_unit = MockHeadUnit::new();
    head_unit.expect_run().returning({
        let car = Arc::clone(&car);
        move |args| {
            let (code, stdout, stderr) = car.lock().unwrap().shell(&args[1..].join(" "));
            Ok(CommandOutput {
                success: code == 0,
                code: Some(code),
                stdout,
                stderr,
                command: format!("adb {}", args.join(" ")),
            })
        }
    });

    let mut log = WorkLog::new();
    let enabled = apply_device_owner_inner(&head_unit, LAUNCHER_PACKAGE, &mut log).unwrap();
    drop(head_unit);

    let warnings = log
        .steps
        .into_iter()
        .filter(|step| step.level == "warn")
        .map(|step| step.message)
        .collect();
    let car = Arc::into_inner(car).unwrap().into_inner().unwrap();
    (enabled, car, warnings)
}

#[test]
fn bluetooth_works_again_after_grant_with_paired_phone() {
    let (enabled, car, warnings) = grant(Car::with_accounts(&[BLUETOOTH, NAVI]));

    assert!(enabled);
    assert!(car.bluetooth_on, "Bluetooth остался выключенным: {warnings:?}");
    assert!(car.disabled_packages.is_empty());
    // Единственное предупреждение — отказ dpm из-за аккаунтов на первой попытке.
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("already some accounts"));
}

#[test]
fn bluetooth_works_again_even_if_device_owner_was_refused() {
    let (enabled, car, _) = grant(Car {
        dpm_works: false,
        ..Car::with_accounts(&[BLUETOOTH])
    });

    assert!(!enabled);
    assert!(car.bluetooth_on);
    assert!(car.disabled_packages.is_empty());
}

#[test]
fn driver_is_told_what_to_do_if_bluetooth_does_not_start() {
    let (enabled, car, warnings) = grant(Car {
        bluetooth_starts: false,
        ..Car::with_accounts(&[BLUETOOTH])
    });

    assert!(enabled);
    assert!(!car.bluetooth_on);
    assert!(
        warnings.last().unwrap().contains("перезагрузите ГУ"),
        "{warnings:?}"
    );
}

#[test]
fn bluetooth_turned_off_by_driver_stays_off() {
    let (enabled, car, warnings) = grant(Car {
        bluetooth_on: false,
        ..Car::with_accounts(&[BLUETOOTH])
    });

    assert!(enabled);
    assert!(!car.bluetooth_on);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

#[test]
fn bluetooth_is_not_touched_when_only_navigator_account_blocks() {
    let (enabled, car, _) = grant(Car::with_accounts(&[NAVI]));

    assert!(enabled);
    assert!(car.bluetooth_on);
    assert!(
        !car.commands.iter().any(|command| command.contains("airplane_mode")
            || command.contains("svc bluetooth")
            || command.contains(&format!("disable-user --user 0 {BLUETOOTH}"))),
        "{:?}",
        car.commands
    );
}
