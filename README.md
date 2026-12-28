# physblock: Aeronautics

Аддон к [physblock](https://github.com/peshkapeshka/physblock) для Minecraft Horizon: блоки Create Aeronautics,
Simulated и Offroad, которых нет в самом physblock. Неофициальный порт, свой код на Rust. Лицензии и заимствования —
`THIRD_PARTY_NOTICES.md`. Модели, текстуры и звуки не хранятся здесь: они берутся из официальных jar, которые
подключает physblock. Копировать их в репозиторий нельзя.

Авторы оригинала: The Simulated Team / The Creators of Aeronautics
([Simulated-Project](https://github.com/Creators-of-Aeronautics/Simulated-Project)) и The Create Team / The Creators of
Create ([Create](https://github.com/Creators-of-Create/Create)). К этому порту они отношения не имеют.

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

Перенесены все блоки, и каждый проверен в игре по `CHECKLIST.md`. Редкие случаи могли остаться непроверенными: пишите
об ошибках в Issues.

Чем аддон отличается от оригинала — `DIFFERENCES.md`, чего не хватает в physblock —
`PHYSBLOCK_REQUESTS.md`.
