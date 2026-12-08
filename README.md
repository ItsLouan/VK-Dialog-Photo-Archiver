<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="96" height="96" alt="VK Archive" />

# VK Archive

Настольное приложение для Windows, macOS и Linux, которое сохраняет переписки, фотоальбомы и медиафайлы ВКонтакте к вам на диск — с офлайн-поиском, галереей, плеером голосовых и статистикой.

[![Release](https://img.shields.io/github/v/release/ItsLouan/VK-Dialog-Photo-Archiver?style=flat-square&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&color=18181b)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/ItsLouan/VK-Dialog-Photo-Archiver/total?style=flat-square&label=%D1%81%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D1%8F&color=27272a)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases)
[![Platforms](https://img.shields.io/badge/%D0%BF%D0%BB%D0%B0%D1%82%D1%84%D0%BE%D1%80%D0%BC%D1%8B-Windows%20%7C%20macOS%20%7C%20Linux-27272a?style=flat-square)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)
[![License](https://img.shields.io/github/license/ItsLouan/VK-Dialog-Photo-Archiver?style=flat-square&label=%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F&color=27272a)](LICENSE)
[![Support](https://img.shields.io/badge/%D0%BF%D0%BE%D0%B4%D0%B4%D0%B5%D1%80%D0%B6%D0%B0%D1%82%D1%8C-CloudTips-27272a?style=flat-square)](https://pay.cloudtips.ru/p/191a048d)

[Скачать](#скачать) · [Скриншоты](#скриншоты) · [Как начать](#как-начать) · [Возможности](#возможности) · [Для разработчиков](#подробнее-о-сборке-и-файлах)

<br />

<img src="docs/images/sync.png" alt="Загрузка диалогов в VK Archive" width="920" />

</div>

---

## Скачать

Готовые сборки публикуются в разделе **[Releases](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)**:

| Система | Файл | Описание |
| --- | --- | --- |
| **Windows 10/11 (x64)** | `VK-Archive_3.0.1_x64-setup.exe` | Установщик в `%LOCALAPPDATA%\VK Archive` без прав администратора, с ярлыком в «Пуске». |
| **Windows 10/11 (Portable)** | `VK-Archive_3.0.1_x64-portable.exe` | Один исполняемый файл без установки. Настройки и архив хранит в `AppData`, рядом с `.exe` ничего не создаёт. |
| **macOS (Apple Silicon)** | `VK-Archive_3.0.1_aarch64.dmg` | Образ `.dmg` для macOS 12+ (M1/M2/M3/M4). |
| **Linux (x64)** | `VK-Archive_3.0.1_amd64.AppImage` / `.deb` | Универсальный `AppImage` или пакет `.deb` для Ubuntu / Debian. |

> [!NOTE]
> При обновлении с `VK Local Archiver 2.x` все ранее скачанные чаты, вложения, настройки и сохранённый вход подхватываются автоматически.

---

## Скриншоты

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/albums.png" alt="Загрузка и галерея фотоальбомов" />
      <br /><sub><b>Альбомы</b> — свои и чужие фотоальбомы, галерея и поиск повторов</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/chats.png" alt="Офлайн-чаты и голосовой плеер" />
      <br /><sub><b>Чаты</b> — сообщения, фотографии, голос и видео без сети</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/stats.png" alt="Статистика по месяцам и часам" />
      <br /><sub><b>Статистика</b> — график по месяцам и тепловая карта 7×24</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/themes.png" alt="Выбор темы оформления" />
      <br /><sub><b>Оформление</b> — 10 цветовых тем, включая Monokai Pink</sub>
    </td>
  </tr>
</table>

---

## Как начать

1. Откройте **Настройки** → нажмите **«Открыть vkhost.github.io»**.
2. Нажмите кнопку **vk.com**, подтвердите доступ и скопируйте **всю адресную строку** браузера (`https://oauth.vk.com/blank.html#access_token=...`).
3. Вернитесь в окно программы — токен подхватится автоматически (либо нажмите **«Из буфера»**). После этого выберите нужные чаты во вкладке **Загрузка** или альбомы во вкладке **Альбомы**.

> [!TIP]
> Чтобы просматривать архив вообще без входа по токену, закажите выгрузку своих данных на [`vk.com/data_protection`](https://vk.com/data_protection) и откройте полученный архив во вкладке **Импорт ZIP**.

---

## Возможности

- **Диалоги и все виды вложений**: фотографии в максимальном разрешении, документы (снимки HEIC с iPhone автоматически конвертируются в JPG с сохранением даты съёмки), видеозаписи (`mp4` и потоки `.m3u8`), голосовые сообщения (`.ogg`/`.mp3` с волной и текстовой расшифровкой), аудиозаписи, стикеры, граффити и пересланные цепочки.
- **Фотоальбомы и поиск дубликатов**: выгрузка личных и системных альбомов («Сохранённые фотографии», «Фотографии на стене», «Фотографии со страницы»), а также открытых альбомов любого пользователя или сообщества по ссылке. Встроенная офлайн-галерея и сверка `SHA-256` для поиска одинаковых файлов между чатами и альбомами.
- **Докачка с места остановки**: повторный запуск скачивает только новые сообщения и недостающие кадры. Работают пауза, остановка и ввод капчи прямо в интерфейсе.
- **Поиск и экспорт без интернета**: мгновенный поиск по тексту переписок и расшифровкам голосовых, выгрузка любого диалога в автономный `.html` или `.json`, а расшифровок — в `.txt`, `.md` и `.json`.
- **Статистика и темы**: помесячный график активности, карта по дням недели и часам, статистика участников и 10 тем оформления (`Obsidian Dark`, `Paper Light`, `Monokai`, `Monokai Pink`, `Dracula`, `Nord`, `Tokyo Night`, `Catppuccin Mocha`, `Gruvbox Dark`, `Solarized Light`).
- **Проверка обновлений**: уведомление о новых выпусках с GitHub Releases и скачивание со сверкой контрольной суммы `SHA-256`.

---

## Подробнее о сборке и файлах

<details>
<summary>Где хранятся данные, проверка SHA-256 и сборка из исходного кода</summary>

### Где лежат данные
- **Windows**: настройки в `%APPDATA%\ItsLouan\VKArchive\config\settings.json`, база `archive.db` и файлы в `%LOCALAPPDATA%\ItsLouan\VKArchive\data\archive` *(если на диске уже есть архив от `2.x` в `VKLocalArchiver`, программа продолжит работать с ним без копирования гигабайтов)*.
- **macOS**: `~/Library/Application Support/io.github.ItsLouan.VKArchive/`
- **Linux**: `~/.config/vkarchive/` и `~/.local/share/vkarchive/archive/`
- **Токен доступа**: по умолчанию живёт только в оперативной памяти; при включённой опции «Запомнить вход» сохраняется в системном хранилище ОС (Windows Credential Manager, macOS Keychain, Linux Secret Service). Подробнее — в [SECURITY.md](SECURITY.md).

### Проверка контрольной суммы
Сверьте хеш скачанного файла с `SHA256SUMS.txt` из релиза:
```powershell
# Windows (PowerShell)
Get-FileHash .\VK-Archive_3.0.1_x64-portable.exe -Algorithm SHA256

# macOS / Linux
shasum -a 256 VK-Archive_3.0.1_*
```

### Стек и сборка из исходников
- **Стек**: Tauri v2 (Rust), React 19, TypeScript, Tailwind CSS v4, SQLite (WAL + FTS5).
- **Расширение для браузера (опционально)**: исходный код коннектора лежит в [`browser-extension/`](browser-extension).

Требования: Node.js `>= 22`, Rust `>= 1.80`, системные зависимости Tauri v2 (MSVC + WebView2 на Windows, Xcode CLT на macOS, `libwebkit2gtk-4.1-dev` на Ubuntu/Debian).

```bash
npm install
npm run tauri dev
```

Тесты и релизная сборка:
```bash
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

</details>

---

Автор — [ItsLouan](https://github.com/ItsLouan) · [Поддержать проект](https://pay.cloudtips.ru/p/191a048d) · Лицензия [MIT](LICENSE) · [История изменений](CHANGELOG.md)
