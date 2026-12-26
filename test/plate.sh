# Табличка: окно имени, общее имя ряда, буфер обмена на второй ряд, соты
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-260}; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; sleep .4; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
at(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; }
ui(){ ./c.sh ui | grep -o '"screen":"[^"]*"'; }
# убрать старые вантузы: сброс присев
q "physblock purge" >/dev/null; q "gamemode creative @s" >/dev/null; q "clear @s" >/dev/null; q "item replace entity @s hotbar.0 with $A:plunger_launcher" >/dev/null; ./c.sh key 1 tap >/dev/null; sleep .4; ./c.sh key lshift down >/dev/null; sleep .2; b right; ./c.sh key lshift up >/dev/null
for k in "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 106.8 180 10" "fill 102 141 102 107 143 103 oak_planks" "item replace entity @s hotbar.1 with $A:red_nameplate 9" "item replace entity @s hotbar.2 with create:clipboard" "item replace entity @s hotbar.3 with minecraft:honeycomb 9" "item replace entity @s hotbar.0 with $A:blue_nameplate 9"; do q "$k" >/dev/null; done; sleep .5
./c.sh key 2 tap >/dev/null; sleep .2; at 103.5 142.5 104; b right; at 104.5 142.5 104; b right; at 105.5 142.5 104; b right; ./c.sh key 1 tap >/dev/null; sleep .2; at 104.5 141.5 104; b right
q "physblock assemble 102 141 102 107 143 104"; ./c.sh key 5 tap >/dev/null; sleep 1.5
at 104.5 142.5 104; b right; sleep .4; echo "имя: $(ui)"; ./c.sh type "Aurora" | cut -c1-120; sleep .3; shot p0; ./c.sh click-at 235 280 >/dev/null; sleep .8; echo "после Готово: $(ui)"; shot p1
# буфер: левой копирует, правой вставляет
./c.sh key 3 tap >/dev/null; sleep .3; at 104.5 142.5 104; b right; sleep .3; shot p2; echo "буфер: $(q 'data get entity @s SelectedItem' 500)"
at 104.5 141.5 104; b left; sleep .7; shot p3
./c.sh key 4 tap >/dev/null; sleep .3; at 104.5 142.5 104; b right; sleep .4; ./c.sh key 5 tap >/dev/null; sleep .2; b right; sleep .3; echo "после сот окно не должно открыться: $(ui)"; shot p4; echo "соты: $(q 'clear @s minecraft:honeycomb 0')"
grep -c panicked game.out; magick p0.png p1.png p2.png +append a_.png; magick p3.png p4.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
