#!/bin/bash
B="$1"; P=${AERO_TMP:?}; T=~/.local/share/horizon/instances/aeronautics-test; cd "$B/physblock-src"
grep -l 'dbg_line\|DBGLAVA' src/*.rs && { echo "ОТЛАДКА ОСТАЛАСЬ"; exit 1; }
cargo test --offline --lib --features horizon-mod-api/testing > $P/t.log 2>&1; grep -E '^error|FAILED|panicked|test result' -A5 $P/t.log | head -30
grep -q 'test result: ok' $P/t.log || { echo "ТЕСТЫ НЕ ПРОШЛИ"; exit 1; }
bash $P/build.sh "$B" > $P/build.out 2>&1 || { echo "СБОРКА НЕ УДАЛАСЬ"; grep -E '^error' -A5 $P/ibuild.log | head -20; exit 1; }
tail -1 $P/build.out; bash $P/start.sh > $P/start.out 2>&1 || { echo "ИГРА УПАЛА"; exit 1; }
timeout 90 bash $P/lava.sh | tee $P/lava.out
[ "$(grep -cE ' 99:(calcite|create:limestone)' $P/lava.out)" = 2 ] || { echo "ЛАВА НЕ ИСПРАВЛЕНА, Aeronautics Test не тронут"; exit 1; }
pgrep -f 'instance aeronautics-test' >/dev/null && { echo "Aeronautics Test ОТКРЫТ, не трогаю"; exit 2; }
mkdir -p $P/old-test && cp -n $T/horizon-native-mods/*.hmod $P/old-test/
cp $P/p.hmod $T/horizon-native-mods/physblock.hmod; cp $P/a.hmod $T/horizon-native-mods/physblock_aeronautics.hmod
timeout 540 ~/.local/bin/horizon-launcher native-build --instance aeronautics-test --version nightly-2026-12-24-ee172b7 --trust-native-code > $P/tbuild.log 2>&1; echo "сборка Aeronautics Test: код $?"; tail -2 $P/tbuild.log | cut -c1-200
