<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="96" height="96" alt="VK Local Archiver" />

# VK Local Archiver

Приложение для Windows, которое сохраняет переписки и медиафайлы ВКонтакте к вам на диск — с офлайн-поиском, плеером голосовых и статистикой.

[![Release](https://img.shields.io/github/v/release/ItsLouan/VK-Dialog-Photo-Archiver?style=flat-square&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&color=18181b)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/ItsLouan/VK-Dialog-Photo-Archiver/total?style=flat-square&label=%D1%81%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D1%8F&color=27272a)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-27272a?style=flat-square&logo=windows&logoColor=white)](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)
[![License](https://img.shields.io/github/license/ItsLouan/VK-Dialog-Photo-Archiver?style=flat-square&label=%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F&color=27272a)](LICENSE)

[Скачать](#скачать) · [Скриншоты](#скриншоты) · [Как начать](#как-начать) · [Возможности](#возможности) · [Для разработчиков](#подробнее-о-сборке-и-файлах)

<br />

<img src="docs/images/sync.png" alt="Загрузка диалогов в VK Local Archiver" width="920" />

</div>

---

## Скачать

Актуальные сборки доступны на странице **[Releases](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest)** (Windows 10/11 x64):

| Вариант | Файл | Что выбрать |
| --- | --- | --- |
| **Установщик (рекомендуется)** | [`VK-Local-Archiver_2.2.1_x64-setup.exe`](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest/download/VK-Local-Archiver_2.2.1_x64-setup.exe) | Ставит программу в `%LOCALAPPDATA%\VK Local Archiver` без прав администратора и создаёт ярлык в «Пуске». |
| **Portable (один файл)** | [`VK-Local-Archiver_2.2.1_x64-portable.exe`](https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest/download/VK-Local-Archiver_2.2.1_x64-portable.exe) | Запускается сразу без установки. Настройки и архив хранит в `AppData`, рядом с `.exe` ничего не создаёт. |

---

## Скриншоты

<table>
  <tr>
    <td align="center" width="33%">
      <img src="docs/images/chats.png" alt="Офлайн-чаты и голосовой плеер" />
      <br /><sub><b>Чаты</b> — сообщения, вложения, голос и видео</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/images/stats.png" alt="Статистика по месяцам и часам" />
      <br /><sub><b>Статистика</b> — график по месяцам и активность 7×24</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/images/themes.png" alt="Выбор темы оформления" />
      <br /><sub><b>Оформление</b> — 10 тем, включая Monokai Pink</sub>
    </td>
  </tr>
</table>

---

## Как начать

1. Откройте **Настройки** → нажмите **«Открыть vkhost.github.io»**.
2. Нажмите кнопку **vk.com**, разрешите доступ и скопируйте **всю адресную строку** браузера (`https://oauth.vk.com/blank.html#access_token=...`).
3. Вернитесь в окно программы — токен подхватится автоматически (или нажмите **«Из буфера»**). После этого перейдите в **Загрузка**, отметьте нужные диалоги и нажмите **«Начать загрузку»**.

> [!TIP]
> Если вы не хотите авторизовываться по токену, закажите свой архив на [`vk.com/data_protection`](https://vk.com/data_protection) и загрузите полученный ZIP-файл во вкладке **Импорт ZIP**.

---

## Возможности

- **Все типы вложений**: фотографии в максимальном качестве, документы (фотографии HEIC с iPhone автоматически конвертируются в JPG с сохранением даты съёмки), видеозаписи (`mp4` и HLS `.m3u8`), голосовые сообщения (`.ogg`/`.mp3` с формой волны и расшифровкой), аудиозаписи, стикеры, граффити и пересланные сообщения.
- **Докачка без дублей**: повторная загрузка скачивает только новые сообщения и недостающие файлы. Поддерживаются пауза, остановка и ввод капчи прямо в окне программы.
- **Поиск и просмотр без интернета**: все переписки индексируются локально, поиск работает сразу по тексту сообщений и расшифровкам голосовых. Диалог можно выгрузить в `.html` или `.json`.
- **Голосовые сообщения**: встроенный плеер со скоростью `1x–2x` и пакетная выгрузка расшифровок в `.txt`, `.md` и `.json`.
- **Статистика и оформление**: график по месяцам (за год, 12 месяцев или всё время), активность по дням недели и часам, вклад участников и 10 тем оформления (`Obsidian Dark`, `Paper Light`, `Monokai`, `Monokai Pink`, `Dracula`, `Nord`, `Tokyo Night`, `Catppuccin Mocha`, `Gruvbox Dark`, `Solarized Light`).
- **Обновления из приложения**: проверка новых релизов на GitHub и загрузка со сверкой `SHA-256`.

---

## Подробнее о сборке и файлах

<details>
<summary>Где хранятся данные, проверка SHA-256 и сборка из исходников</summary>

### Где лежат данные
- **Настройки**: `%APPDATA%\ItsLouan\VKLocalArchiver\config\settings.json`
- **База SQLite (`archive.db`), медиафайлы и экспорты**: `%LOCALAPPDATA%\ItsLouan\VKLocalArchiver\data\archive` *(папку можно поменять в настройках)*
- **Токен доступа**: по умолчанию только в памяти; при включённой галочке «Запомнить вход» — в Диспетчере учётных данных Windows. Подробнее — в [SECURITY.md](SECURITY.md).

### Проверка контрольной суммы
Сравните хеш скачанного `.exe` с файлом `SHA256SUMS.txt` из релиза:
```powershell
Get-FileHash .\VK-Local-Archiver_2.2.1_x64-portable.exe -Algorithm SHA256
```

### Стек и сборка из исходного кода
- **Стек**: Tauri v2 (Rust), React 19, TypeScript, Tailwind CSS v4, SQLite (WAL + FTS5).
- **Опциональное расширение для браузера**: исходный код лежит в папке [`browser-extension/`](browser-extension).

Требования для сборки на Windows: Node.js `>= 20`, Rust `>= 1.80`, Visual Studio Build Tools 2022 (C++ MSVC + Windows SDK), WebView2 Runtime.

```powershell
npm install
npm run tauri dev
```

Проверка и сборка релиза:
```powershell
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

</details>

---

Автор — [ItsLouan](https://github.com/ItsLouan) · Лицензия [MIT](LICENSE) · [История изменений](CHANGELOG.md)
