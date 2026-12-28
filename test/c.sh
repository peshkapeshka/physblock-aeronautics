#!/bin/bash
# Последняя сборка игры на том Horizon, что записан в horizon-mod.toml.
rev=$(sed -n 's/^horizon = "\(.......\).*/\1/p' "$(dirname "$0")/../horizon-mod.toml")
game=$(ls -td ~/.local/share/horizon-launcher/versions/native-"$rev"-*/ | head -1)
exec timeout 40 "${game}horizon-ctl" --socket ${AERO_TMP:?}/aero.sock "$@"
