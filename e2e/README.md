# E2E: кнопка «Выдать Device Owner для Tenet Launcher» на прошивке ГУ

Тест запускает настоящий код установщика через настоящий `adb` на эмуляторе с прошивкой Tenet T8.
У лаунчера отобраны все права; после кнопки он Device Owner, у него есть все разрешения и доступ к
уведомлениям, служба уведомлений подключена, а Bluetooth снова работает. В обычный `cargo test` он
не входит — включается флагом `e2e`.

Из прошивки берутся `BluetoothManagerService`, `svc`, `dpm` и права `shell`. Служба Bluetooth
DesaySV в эмуляторе не работает (нет контроллера), её заменяет `bluetooth-stub/`: она включается по
команде прошивки и держит PBAP-аккаунт телефона, из-за которого Android отказывает в Device Owner.

## Что подготовить

- эмулятор с прошивкой T8 (в репозитории лаунчера — `tenet-emu/t8`) с доступным `adb root`;
- отладочная сборка Tenet Launcher на нём (отладочная нужна, чтобы снимать Device Owner);
- Android SDK с `platforms/android-30` и `build-tools`, JDK 17, Python 3, Rust.

`prepare.py` перезапускает Android на эмуляторе и отбирает у лаунчера Device Owner и все права. Не
запускайте его на машине.

## Запуск

```bash
export ANDROID_SDK_ROOT=/path/to/android-sdk
export E2E_SERIAL=emulator-5554      # эмулятор, а не ГУ
# export E2E_ADB=/path/to/adb        # если adb нет в PATH

python e2e/prepare.py
cargo test --lib --manifest-path src-tauri/Cargo.toml --features e2e e2e:: -- --nocapture
```

Перед каждым повтором снова запускайте `prepare.py`: Device Owner назначается один раз. Заглушка
живёт в памяти эмулятора и исчезает после его перезагрузки.
