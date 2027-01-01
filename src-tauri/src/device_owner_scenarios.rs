//! Кнопка «Выдать Device Owner для Tenet Launcher»: права лаунчера и Device Owner на ГУ, где аккаунты
//! мешают `dpm`. Ответы команд сняты с прошивки Tenet T8.

use super::*;
use std::sync::{Arc, Mutex};

const ADMIN: &str = "com.tenet.launcher/com.tenet.launcher.install.TenetDeviceAdminReceiver";
const LISTENER: &str = "com.tenet.launcher/com.tenet.launcher.car.ClusterMediaListenerService";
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
    /// Разрешения и appops, которые есть у лаунчера.
    rights: Vec<String>,
    /// Android пускает к уведомлениям тех, кого разрешил shell.
    notifications_open: bool,
    allowed_listeners: Vec<String>,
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
            rights: Vec::new(),
            notifications_open: true,
            allowed_listeners: Vec::new(),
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
        if let Some(permission) = command.strip_prefix("pm grant com.tenet.launcher ") {
            return self.grant_permission(permission);
        }
        if let Some(op) = command
            .strip_prefix("appops set com.tenet.launcher ")
            .and_then(|rest| rest.strip_suffix(" allow"))
        {
            if matches!(op, "SCHEDULE_EXACT_ALARM" | "USE_EXACT_ALARM") {
                return (255, String::new(), format!("Error: Unknown operation string: {op}\n"));
            }
            self.rights.push(op.to_string());
            return ok("");
        }
        if let Some(listener) = command.strip_prefix("cmd notification allow_listener ") {
            if self.notifications_open {
                self.allowed_listeners.push(listener.to_string());
            }
            return ok("");
        }

        match command {
            "pm list packages com.tenet.launcher" => ok("package:com.tenet.launcher\n"),
            "cmd package query-services --components --query-flags 512 \
             -a android.service.notification.NotificationListenerService com.tenet.launcher" => {
                ok("com.tenet.launcher/.car.ClusterMediaListenerService\n")
            }
            "dumpsys notification" => ok(&self.dumpsys_notification()),
            "cmd appops get com.tenet.launcher android:mock_location" => ok("MOCK_LOCATION: allow\n"),
            "dumpsys deviceidle whitelist +com.tenet.launcher" => ok("Added: com.tenet.launcher\n"),
            "cmd appops set com.tenet.launcher AUTO_REVOKE_PERMISSIONS_IF_UNUSED ignore"
            | "setprop persist.sys.sv.isl true"
            | "am force-stop com.tenet.launcher" => ok(""),
            "monkey -p com.tenet.launcher -c android.intent.category.LAUNCHER 1" => {
                ok("Events injected: 1\n")
            }
            "dumpsys device_policy" if self.device_owner => ok(
                "Current Device Policy Manager state:\n  Device Owner: \n    \
                 admin=ComponentInfo{com.tenet.launcher/com.tenet.launcher.install.TenetDeviceAdminReceiver}\n    \
                 name=\n    package=com.tenet.launcher\n    isOrganizationOwnedDevice=true\n    User ID: 0\n",
            ),
            "dumpsys device_policy" => ok(
                "Current Device Policy Manager state:\n\n  Enabled Device Admins (User 0, provisioningState: 0):\n",
            ),
            "cmd package query-receivers --components --query-flags 512 \
             -a android.app.action.DEVICE_ADMIN_ENABLED com.tenet.launcher" => {
                ok("com.tenet.launcher/.install.TenetDeviceAdminReceiver\n")
            }
            "dumpsys package com.tenet.launcher" => ok(
                "    requested permissions:\n      android.permission.INTERNET\n      \
                 android.permission.RECORD_AUDIO\n      android.permission.BLUETOOTH_CONNECT\n      \
                 android.permission.WRITE_SECURE_SETTINGS\n      \
                 android.permission.WRITE_EXTERNAL_STORAGE: restricted=true\n    install permissions:\n      \
                 android.permission.INTERNET: granted=true\n",
            ),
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

    fn grant_permission(&mut self, permission: &str) -> (i32, String, String) {
        let refusal = match permission {
            "android.permission.INTERNET" => {
                "java.lang.SecurityException: Permission android.permission.INTERNET requested by com.tenet.launcher \
                 is not a changeable permission type\n"
            }
            "android.permission.BLUETOOTH_CONNECT" => {
                "java.lang.IllegalArgumentException: Unknown permission: android.permission.BLUETOOTH_CONNECT\n"
            }
            _ => {
                self.rights.push(permission.to_string());
                return (0, String::new(), String::new());
            }
        };
        (255, String::new(), format!("\nException occurred while executing 'grant':\n{refusal}"))
    }

    fn dumpsys_notification(&self) -> String {
        let (allowed, enabled): (String, String) = match self.allowed_listeners.first() {
            Some(listener) => (
                format!("      {} (user: 0 isPrimary: true)\n", self.allowed_listeners.join(":")),
                format!("      ComponentInfo{{{listener}}}\n"),
            ),
            None => Default::default(),
        };
        format!(
            "Current Notification Manager state:\n  Notification listeners:\n    Allowed notification listeners:\n\
             {allowed}    All notification listeners ({}) enabled for current profiles:\n{enabled}    \
             Live notification listeners (1):\n      \
             ComponentInfo{{android.ext.services/android.ext.services.notification.Assistant}} (user 0): \
             android.service.notification.INotificationListener$Stub$Proxy@466c113 GUEST\n",
            self.allowed_listeners.len()
        )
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

/// Проводит работу установщика с ГУ и возвращает её результат и ГУ после неё.
fn with_car<T>(car: Car, work: impl FnOnce(&dyn HeadUnit) -> T) -> (T, Car) {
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

    let result = work(&head_unit);
    drop(head_unit);
    (result, Arc::into_inner(car).unwrap().into_inner().unwrap())
}

fn warnings(steps: Vec<Step>) -> Vec<String> {
    steps
        .into_iter()
        .filter(|step| step.level == "warn")
        .map(|step| step.message)
        .collect()
}

/// Выдаёт Device Owner лаунчеру и возвращает результат, ГУ после выдачи и предупреждения журнала.
fn grant(car: Car) -> (bool, Car, Vec<String>) {
    let mut log = WorkLog::new();
    let (enabled, car) =
        with_car(car, |adb| apply_device_owner_inner(adb, LAUNCHER_PACKAGE, &mut log).unwrap());
    (enabled, car, warnings(log.steps))
}

/// Нажимает «Выдать Device Owner для Tenet Launcher».
fn press_button(car: Car) -> (bool, Car, Vec<String>) {
    let (result, car) = with_car(car, |adb| grant_launcher_owner(adb).unwrap());
    (result.enabled, car, warnings(result.steps))
}

#[test]
fn button_gives_the_launcher_everything_it_lacks() {
    let (enabled, car, warnings) = press_button(Car::with_accounts(&[BLUETOOTH]));

    assert!(enabled);
    assert!(car.bluetooth_on);
    assert_eq!(car.allowed_listeners, [LISTENER]);
    for right in [
        "android.permission.RECORD_AUDIO",
        "android.permission.WRITE_SECURE_SETTINGS",
        "android.permission.WRITE_EXTERNAL_STORAGE",
        "SYSTEM_ALERT_WINDOW",
        "REQUEST_INSTALL_PACKAGES",
        "android:mock_location",
    ] {
        assert!(car.rights.iter().any(|given| given == right), "нет {right}: {:?}", car.rights);
    }
    // Единственное предупреждение — отказ dpm из-за аккаунтов на первой попытке.
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(car.commands.last().unwrap().starts_with("monkey -p com.tenet.launcher"));
}

/// Device Owner выдали раньше, а песни на приборке нет: кнопку нажимают ещё раз.
#[test]
fn launcher_that_is_already_the_owner_gets_the_notifications() {
    let (enabled, car, _) = press_button(Car {
        device_owner: true,
        ..Car::with_accounts(&[BLUETOOTH, NAVI])
    });

    assert!(enabled);
    assert_eq!(car.allowed_listeners, [LISTENER]);
    assert!(
        !car.commands.iter().any(|command| command.contains("disable-user")),
        "{:?}",
        car.commands
    );
}

/// allow_listener отвечает успехом, даже когда доступа нет.
#[test]
fn driver_is_told_if_android_does_not_open_the_notifications() {
    let (enabled, _, warnings) = press_button(Car {
        notifications_open: false,
        ..Car::with_accounts(&[])
    });

    assert!(enabled);
    assert!(
        warnings.iter().any(|warning| warning.contains("не открыл доступ к уведомлениям")),
        "{warnings:?}"
    );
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
