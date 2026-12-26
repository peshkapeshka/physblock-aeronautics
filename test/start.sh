#!/bin/bash
P=${AERO_TMP:?рабочая папка}
setsid nohup ~/.local/bin/horizon-launcher play --instance pb-aero-dev --world aeroqa --creative --arg=--control-socket --arg=$P/aero.sock --arg=--offscreen > $P/game.out 2>&1 </dev/null & disown
for i in $(seq 40); do $P/c.sh --timeout 3 hello >/dev/null 2>&1 && break; pgrep -f "instance pb-aero-dev" >/dev/null || { echo "игра упала"; exit 1; }; sleep 2; done
$P/c.sh wait-ready | cut -c1-60
