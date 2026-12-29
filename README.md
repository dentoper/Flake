<p align="center">
  <a href="https://github.com/dentoper/Flake/releases/tag/v3.3.0"><img src="docs/winter.svg" width="100%" alt="Flake 3.3.0 · Снег на рабочем столе Windows x64"></a>
</p>

<p align="center">
  <a href="https://github.com/dentoper/Flake/releases/download/v3.3.0/Flake.exe"><img src="docs/exe.svg" width="32%" alt="Скачать Flake.exe для Windows x64"></a>
  <a href="https://github.com/dentoper/Flake/releases/download/v3.3.0/Flake-3.3.0-win64.zip"><img src="docs/zip.svg" width="32%" alt="Скачать портативную версию в ZIP"></a>
  <a href="https://github.com/dentoper/Flake/releases/tag/v3.3.0"><img src="docs/news.svg" width="32%" alt="Что нового в версии 3.3.0"></a>
</p>

<p align="center">
  <a href="https://github.com/dentoper/Flake/releases/tag/v3.3.0"><img src="https://img.shields.io/github/downloads/dentoper/Flake/v3.3.0/total?style=flat-square&amp;label=%D0%A1%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D1%8F%203.3.0&amp;labelColor=193853&amp;color=80e0f6" height="25" alt="Скачивания версии 3.3.0"></a>
  <a href="https://github.com/dentoper/Flake/releases"><img src="https://img.shields.io/github/downloads/dentoper/Flake/total?style=flat-square&amp;label=%D0%92%D1%81%D0%B5%D0%B3%D0%BE%20%D1%81%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D0%B9&amp;labelColor=193853&amp;color=ffda91" height="25" alt="Скачивания всех версий"></a>
</p>

**Flake** превращает рабочий стол Windows в зимний пейзаж. Снег ложится на окна и копится над панелью задач. За окном можно устроить метель, на окнах зажечь гирлянды, а на уборку отправить пингвина с лопатой.

## Первый снег

1. Скачай **Flake.exe** и запусти его. Если выбрал ZIP, сначала распакуй архив. Установка не нужна.
2. Во вкладке **«Снегопад»** выбери погоду и направление ветра. Для вечернего настроения включи гирлянду «Волна» и живые обои «Домик в лесу».
3. Закрой настройки. Снег продолжит падать, а клики в обычном режиме пройдут сквозь снежинки. Чтобы снова открыть настройки, нажми правой кнопкой на снежинку в трее.

<p align="center">
  <img src="docs/settings.png" width="804" alt="Настройки Flake. Интенсивность снегопада, ветер, сугробы, гирлянда и живые обои">
</p>

## Как слепить снеговика

Дождись сугроба над панелью задач или на верхнем крае окна. Нажми **Ctrl + Alt + S**, зажми левую кнопку мыши на сугробе и проведи по нему. Снежок растёт, пока собирает снег. Подними его в воздух и перенеси туда, где будет стоять снеговик.

Положи второй шар на первый. Можно добавить третий, снять верхний правой кнопкой или перетащить снеговика целиком. Осторожнее с высотой — если уронить снеговика, он разобьётся. Нажми **Esc**, чтобы вернуться к работе.

| Действие | Управление |
| --- | --- |
| Остановить или возобновить снегопад | **Ctrl + Alt + P** или левый клик по снежинке в трее |
| Смахнуть снег с окна | **Ctrl + Alt + M** и проведи варежкой по сугробу |
| Включить или выключить режим снежков | **Ctrl + Alt + S** |
| Убрать снег со всех экранов | **Уборка → Лопата** |
| Вызвать снегоуборщик | **Уборка → Выехать сейчас** |
| Закрыть приложение | Правый клик по снежинке в трее → **Выход** |

## Что нового в 3.3.0

- [Buddy](https://github.com/dentoper/Buddy) ловит снежинки и оставляет следы на снегу. Для игры запусти обе программы и включи связь с Flake в настройках Buddy. Снегопад работает и самостоятельно.
- Анимация работает с частотой 24 кадра в секунду.
- Flake сообщает о новых версиях. Проверить релиз можно и вручную через меню снежинки в трее.

[Открыть все выпуски на GitHub →](https://github.com/dentoper/Flake/releases)

<details>
<summary><strong>Настройки и обновление</strong></summary>

Настройки хранятся в <code>%APPDATA%\Flake\settings.ini</code>. Пауза и режим мыши действуют до выхода. Повторный запуск открывает настройки и возобновляет снегопад.

Через несколько секунд после запуска и затем каждые 12 часов программа проверяет последний стабильный релиз на GitHub. Вручную это можно сделать через **«Проверить обновления…»** в трее. Если вышла новая версия, выберите **«Обновить»**, чтобы открыть страницу релиза в браузере, или **«Позже»**, чтобы закрыть окно. При недоступности GitHub фоновая проверка повторится через час.

Запрос к GitHub содержит название и версию приложения. Файлы, настройки и данные рабочего стола не отправляются. Загрузка и замена EXE выполняются вручную.

Для обновления выбери **«Выход»** в трее, замени старый файл <code>Flake.exe</code> новым и запусти его.

</details>

<details>
<summary><strong>Сборка из исходников</strong></summary>

Flake написан на Rust и использует Win32. Для сборки под Windows x64 подойдёт стабильный Rust с целью <code>x86_64-pc-windows-gnu</code>. В PowerShell из корня проекта выполни

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
cargo +stable-x86_64-pc-windows-gnu test --release --locked
cargo +stable-x86_64-pc-windows-gnu build --release --locked
```

Готовое приложение появится в <code>target\release\Flake.exe</code>.

</details>
