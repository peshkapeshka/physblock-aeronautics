#!/bin/bash
# сборка аддона и physblock в тестовый инстанс
P=${AERO_TMP:?рабочая папка}; I=~/.local/share/horizon/instances/pb-aero-dev; cd "$1/physblock-src"
$P/c.sh quit >/dev/null 2>&1
sh tools/addon.sh pack . $P/p.hmod >/dev/null && sh tools/addon.sh pack ../physblock-aeronautics $P/a.hmod >/dev/null || exit 1
cp $P/p.hmod $I/horizon-native-mods/physblock.hmod; cp $P/a.hmod $I/horizon-native-mods/physblock_aeronautics.hmod
timeout 540 ~/.local/bin/horizon-launcher native-build --instance pb-aero-dev --version nightly-2026-12-31-b7fad5b --trust-native-code > $P/ibuild.log 2>&1; echo "exit $?"
V=$(tail -n1 $P/ibuild.log | cut -d" " -f1); case $V in native-*) sed -i "s#versions/[^/]*/horizon-ctl#versions/$V/horizon-ctl#" $P/c.sh; echo $V;; *) echo "сборка не удалась"; exit 1;; esac
