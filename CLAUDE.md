# CielMusic

Клиент Яндекс Музыки для Windows на Rust. Внешний вид и движок выросли из [Rustify](https://github.com/Davidonchik/rustify), каталог и поток написаны под Яндекс Музыку.

## Команды

```sh
cargo run -p imusic                     # запуск
cargo test --workspace                  # все тесты
cargo check -p imusic --bins --target x86_64-pc-windows-gnu   # проверка кода для Windows на Linux
scripts/ui-lab.sh walk every_page       # снимки интерфейса на выдуманных данных, без сети (Linux)
scripts/ui-lab.sh run                   # то же самое в окне
scripts/package-windows.ps1             # exe и установщик в dist/windows, после cargo build --release
python scripts/app-icons.py             # иконки
```

## Карта кода

- `crates/imusic-core`: сервер Яндекса. `client.rs` запросы, `yandex.rs` разбор ответов, `audio.rs` ссылка на поток, `wave.rs` «Моя волна», `actions.rs` лайки и плейлисты, `lyrics.rs` и `genius.rs` тексты, `login.rs` токен, `local_files.rs` файлы с диска.
- `crates/imusic-audio`: декодер, эквалайзер, переходы, темп, спектр, вывод звука.
- `crates/imusic-player`: очередь, повтор, предзагрузка, отзывы о прослушивании.
- `crates/imusic`: окно. `main.rs` запуск и вход, `yandex_login.rs` окно входа (отдельный процесс `--login`), `model.rs` настройки и маршруты, `worker.rs` фоновые запросы, `shell.rs` общая раскладка и Liquid Glass, `classic.rs`, `studio.rs` две другие темы, `pages.rs` и `library.rs` страницы, `quick.rs` быстрый поиск во втором окне, `lab/` тестовые прогоны.
- `vendor/rust-glass`: библиотека интерфейса на wgpu.

Интерфейс рисуется заново каждый кадр: функция страницы получает `ui` и сразу возвращает нажатия. Запросы уходят в `Jobs`, ответы приходят событиями.

## Версии и обновления

Версия это цифры номера сборки в GitHub Actions: сборка 38 = `0.3.8`, 40 = `0.4.0`, 100 = `1.0.0` (`IMUSIC_BUILD_NUMBER`, см. `crates/imusic/build.rs` и `scripts/package-windows.ps1`). Без него версия из `Cargo.toml`, она же в заголовке `RELEASE_NOTES.md`.

Обновления программа берёт из релизов `ctyzc/CielMusic`. Релиз создаёт workflow из `main`, пока репозиторий закрыт, релизов нет.

Адреса внутри программы: `ym:track:1`, `ym:album:1`, `ym:artist:1`, `ym:playlist:владелец_номер`, `ym:collection:tracks`, `ym:wave:…`, `ym:local:…`.

## Имя

Программа называется CielMusic, до 0.1.1 была I'Music. Старое имя осталось там, где по нему находят данные и прежнюю версию: папка данных `imusic`, ключ установки `Uninstall\IMusic`, мьютекс и метка окна `IMusic.Player.v1`, `com.imusic.IMusic`, идентификатор `io.github.ctyzc.IMusic` в Linux, пакеты `imusic-*` и переменные `IMUSIC_*`. Не менять, иначе пропадут вход и настройки или заработают сразу две программы.

Иконка и логотип рисуются из `assets/logo` скриптом `scripts/app-icons.py`.

## Правила

- Токен не печатать, не логировать, не класть в тесты. Логин и пароль вводит только человек на странице Яндекса.
- Проверки не меняют настоящий аккаунт.
- Ответы сервера не выдумывать: если формат неизвестен, так и написать.
- Никаких личных данных в коде, коммитах и снимках экрана.
- Новый текст: `tr("English")` и перевод в `i18n/ru.json`.
- `main` всегда рабочий, изменения через ветки и pull request.
