# physblock: Aeronautics

Аддон к [physblock](https://github.com/peshkapeshka/physblock) для Minecraft Horizon: блоки Create Aeronautics,
Simulated и Offroad, которых нет в самом physblock. Неофициальный порт, свой код на Rust. Лицензии и заимствования —
`THIRD_PARTY_NOTICES.md`. Модели, текстуры и звуки не хранятся здесь: они берутся из официальных jar, которые
подключает physblock. Копировать их в репозиторий нельзя.

**Помощнику на ПК: сначала прочитай `WORK_SPLIT.md`, раздел «Начни отсюда».** Все блоки готовы, дальше слияние, сборка и
проверка в игре.

## Если здесь только `physblock-aeronautics.bundle`

Это весь репозиторий git одним файлом, пока на ПК автора нет ключа для `git push`:

```bash
git clone -b main physblock-aeronautics.bundle physblock-aeronautics
```

## Что нужно

* physblock **0.1.4 из ветки `main`** (номер версии не менялся, готовый пакет 0.1.4 не подойдёт: аддону нужны новые
  `api::links`, `api::bearings`, `Bodies::inverse_mass` и второй вал в `api::kinetics`).
* Horizon SDK в `physblock/.horizon/sdk`: скачивается командой `cargo horizon-mod check` в папке physblock (как её
  поставить — README physblock, «Сборка из исходников»). Коммит Horizon — в
  `horizon-mod.toml`.
* Rust 1.99, Python 3.

## Проверка без игры

Папки `physblock` и `physblock-aeronautics` лежат рядом:

```bash
cd physblock
sh tools/addon.sh check ../physblock-aeronautics
(cd ../physblock-aeronautics/target/addon-check && cargo test --offline)
sh tools/addon.sh pack ../physblock-aeronautics physblock_aeronautics.hmod
```

`check` проверяет типы и создаёт `target/addon-check`, без него тесты не запустятся. `test/tags.py АДДОН PHYSBLOCK
ИНСТАНС` ищет теги, которых никто не объявил (нужны jar инстанса).

Данные блоков собирают генераторы из исходников [Simulated-Project](https://github.com/Creators-of-Aeronautics/Simulated-Project):
`python3 -I tools/gen_hot_air.py ПАПКА` и `python3 -I tools/gen_simulated.py ПАПКА`. Правьте генератор, а не JSON.

`test/*.sh` — сцены для проверки в игре. Они рассчитаны на тестовый инстанс `pb-aero-dev` на ПК автора и
переменную `AERO_TMP`; без игры не работают.

## Что готово

Проверено в игре: оболочки, горелка и паровой клапан, левитит, пропеллеры, датчики, лазеры, картофельная пушка,
навигационный стол, рычаг тяги, следящий подшипник, штурвал, торсионная пружина, направленный и модулирующий приёмники.
У каждого остались мелкие непроверенные случаи (на движущейся постройке, на стене, у части — звуки).

Проверено в игре и это: редстоун-магнит, ручки, портативный двигатель, пружина, именные таблички, соединяющий клей.

Написано в облаке и проверено только тестами без игры: буровая голова, камнерезное колесо, шнек, стыковочный разъём,
печатная машинка, творческий посох, пусковая установка вантуза, схема конструкции, подсказки, море Края, обучающие сцены,
рецепты в книге, музыка полёта, точки механической руки. Что смотреть в игре — `CHECKLIST.md`.

Не начатых блоков нет. Чем аддон отличается от оригинала — `DIFFERENCES.md`, чего не хватает в physblock —
`PHYSBLOCK_REQUESTS.md`.
