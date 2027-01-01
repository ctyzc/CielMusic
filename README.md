<p align="center"><img src="assets/cielmusic_logo_512.png" width="128" alt=""></p>

<h1 align="center">CielMusic</h1>

<p align="center">
  <b>Неофициальный клиент Яндекс Музыки для Windows.</b><br>
  Написан на Rust. Интерфейс рисуется сам, без встроенного браузера.
</p>

<p align="center">
  <a href="https://github.com/ctyzc/CielMusic/actions/workflows/windows.yml"><img src="https://github.com/ctyzc/CielMusic/actions/workflows/windows.yml/badge.svg?branch=main" alt="Сборка"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4" alt="Windows 10 и 11">
  <img src="https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT"></a>
</p>

<p align="center">
  <a href="#установка">Установка</a> ·
  <a href="#что-умеет">Возможности</a> ·
  <a href="#вход-и-данные">Вход и данные</a> ·
  <a href="#сборка-из-исходников">Сборка</a>
</p>

<p align="center"><img src="docs/screenshots/glass.jpg" width="860" alt="Тема Classic"></p>

> [!NOTE]
> CielMusic не связан с Яндексом и не одобрен им. Нужен свой аккаунт Яндекс Музыки, для части треков нужна подписка Плюс.

## Что умеет

| | |
| --- | --- |
| 🌊 **Яндекс Музыка** | «Моя волна», волны по треку, альбому и артисту, поиск, «Мне нравится», плейлисты. Лайки и изменения плейлистов сохраняются в аккаунте |
| 🎨 **Три темы** | Classic, Spotify и Studio, 12 цветовых схем и свои цвета |
| 🎤 **Тексты песен** | Синхронные из Яндекса, а если их нет, обычные с Genius |
| 🎚️ **Звук** | Эквалайзер, плавные переходы, темп и тональность, выравнивание громкости, выбор устройства |
| 🪟 **Windows** | Мини-плеер, значок в трее, медиаклавиши, глобальные горячие клавиши, автозапуск |
| 📊 **Статистика** | Сколько и что вы слушали. Считается на вашем компьютере |
| 💾 **Без сети** | Скачанные треки и свои файлы с диска |
| 🌍 **Языки** | Русский, английский |

## Как выглядит

| Classic | Spotify |
| --- | --- |
| ![Тема Classic](docs/screenshots/classic.jpg) | ![Тема Spotify](docs/screenshots/spotify.jpg) |
| **Studio** | **Страница артиста** |
| ![Тема Studio](docs/screenshots/studio.jpg) | ![Страница артиста](docs/screenshots/artist.jpg) |
| **Статистика** | **Выбор темы** |
| ![Статистика прослушиваний](docs/screenshots/statistics.jpg) | ![Страница тем](docs/screenshots/themes.jpg) |

<sub>На снимках выдуманная тестовая библиотека.</sub>

## Установка

Нужна Windows 10 или 11 (x64 или ARM64) и WebView2, он обычно уже есть в системе.

1. Откройте [последний релиз](https://github.com/ctyzc/CielMusic/releases/latest).
2. Скачайте `CielMusic-…-windows-x86_64-Setup.exe` (обычный компьютер) или `CielMusic-…-windows-aarch64-Setup.exe` (Windows на ARM). Он устанавливает программу без прав администратора.
3. Файлы без `-Setup` запускаются без установки.

Дальше программа сама сообщает о новой версии и по нажатию кнопки скачивает и ставит её.

Версия ранняя. Файлы не подписаны, поэтому SmartScreen может спросить подтверждение. Каталог работает только там, где доступна Яндекс Музыка.

## Вход и данные

- Логин и пароль вводятся на странице Яндекса в отдельном окне, программа их не получает.
- Токен хранится на вашем компьютере, зашифрован средствами Windows (DPAPI) и не пишется в журналы. Выход из аккаунта его удаляет.
- Программа обращается к Яндексу, к Genius за текстами и к GitHub за обновлениями.
- Телеметрии нет.

## Сборка из исходников

Нужны [Rust](https://rustup.rs) и «Средства сборки C++» из Visual Studio.

```sh
cargo run --release -p imusic
cargo test --workspace
```

Готовый файл: `target/release/CielMusic.exe`. Сборка под Linux нужна в основном для разработки.

Дальше: [карта кода](CLAUDE.md) · [как предложить изменение](CONTRIBUTING.md) · [как сделать цветовую схему](themes/README.md)

## Лицензия

[MIT](LICENSE). Интерфейс и звуковой движок выросли из [Rustify](https://github.com/Davidonchik/rustify), спасибо его авторам. Всё чужое перечислено в [NOTICE.md](NOTICE.md).
