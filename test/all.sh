#!/bin/bash
# Проверка аддона, затем тесты, теги и сборка рядом
P=${AERO_TMP:?рабочая папка}; B=$1; cd $B/physblock-src
sh tools/addon.sh check ../physblock-aeronautics > $P/chk.log 2>&1; if grep -E '^error|error(\[|:)' -A8 $P/chk.log | head -40 | grep .; then echo СТОП; exit 1; fi
(cargo test --offline --lib --features horizon-mod-api/testing > $P/pt.log 2>&1; grep -E 'test result|FAILED|^error|panicked' -A3 $P/pt.log | head -20) &
(cd ../physblock-aeronautics/target/addon-check && cargo test --offline > $P/tt.log 2>&1; grep -E 'test result.* [1-9][0-9]* passed|FAILED|^error|panicked' -A3 $P/tt.log | head) &
(python3 $P/tags.py ../physblock-aeronautics . ~/.local/share/horizon/instances/pb-aero-dev 2>&1 | tail -1) &
(bash $P/build.sh $B; grep -iE '^error' -A6 $P/ibuild.log | head) & wait
if grep -qiE '^error' $P/ibuild.log || grep -q FAILED $P/pt.log $P/tt.log; then echo СТОП; exit 1; fi; echo готово
