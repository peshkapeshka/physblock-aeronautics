#!/bin/bash
exec timeout 40 ~/.local/share/horizon-launcher/versions/native-ee172b7-b2e791f0dd18/horizon-ctl --socket ${AERO_TMP:?}/aero.sock "$@"
