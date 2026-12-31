# Чужая работа внутри CielMusic

| Что | Где | Авторы и лицензия |
| --- | --- | --- |
| [Rustify](https://github.com/Davidonchik/rustify) | Интерфейс, звуковой движок и плеер выросли из него. Адаптер Яндекс Музыки, вход, «Моя волна», иконка, русские тексты и часть экранов написаны заново | Davidonchik, Glongq и другие участники, MIT, см. [LICENSE](LICENSE) |
| [rust-glass](https://github.com/MasterKPG/rust-glass) | `vendor/rust-glass`, с изменениями из Rustify | MasterKPG, MIT или Apache-2.0, тексты лежат в папке |
| [symphonia-codec-vorbis](https://github.com/pdeljanov/Symphonia) | `vendor/symphonia-codec-vorbis`, с одним исправлением | Philip Deljanov, MPL-2.0 |
| [Onest](https://github.com/google/fonts/tree/main/ofl/onest) | `assets/fonts` | The Onest Project Authors, SIL OFL 1.1, текст в `OFL.txt` |
| [IPADIC](https://deb.debian.org/debian/pool/main/m/mecab-ipadic/) 2.7.0 | `crates/imusic-core/src/readings/data/japanese.bin`, чтения японских слов | Nara Institute of Science and Technology, своя свободная лицензия, [текст](crates/imusic-core/src/readings/data/NOTICE.md) |
| [Unihan](https://www.unicode.org/) 16.0.0 | `crates/imusic-core/src/readings/data/chinese.bin`, чтения иероглифов | Unicode, Inc., Unicode License V3, [текст](crates/imusic-core/src/readings/data/NOTICE.md) |

Остальные библиотеки подключены через Cargo, их версии записаны в `Cargo.lock`.

Из Rustify не взяты шрифты Spotify и модуль, который расшифровывает музыку Spotify.

«Яндекс Музыка» принадлежит ООО «Яндекс». CielMusic не связан с Яндексом и не одобрен им.
