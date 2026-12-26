# 25: подсказки предметов с Shift и в очках; 3: удержание W открывает сцену
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "gamemode survival @s" "clear @s" "item replace entity @s armor.head with create:goggles"; do q "$k"; done
i=0; for x in minecraft:iron_block minecraft:slime_block minecraft:white_wool $A:propeller_bearing $A:auger_shaft $A:docking_connector $A:music_disc_cloud_skipper $A:white_envelope $A:spring; do q "item replace entity @s hotbar.$i with $x"; i=$((i+1)); done
sleep .4; ./c.sh open-inventory >/dev/null; sleep .4; ./c.sh screen > screen.json
hov(){ ./c.sh scroll-at $((155+$1*18+8)) $((252-83+142+8)) 0 >/dev/null; sleep .25; }
n=0; for i in 0 1 2 6; do hov $i; shot h$n; n=$((n+1)); done
./c.sh key lshift down >/dev/null; for i in 3 4 8; do hov $i; shot h$n; n=$((n+1)); done; ./c.sh key lshift up >/dev/null
hov 4; ./c.sh key w down >/dev/null; sleep 1.6; ./c.sh key w up >/dev/null; sleep 1; shot h7; ./c.sh ui | cut -c1-80; ./c.sh key escape tap >/dev/null; sleep .3; ./c.sh key escape tap >/dev/null; q "gamemode creative @s"
grep -c panicked game.out; magick h0.png h1.png h2.png h3.png +append a_.png; magick h4.png h5.png h6.png h7.png +append b_.png; magick a_.png b_.png -append -resize 2000x p.png
