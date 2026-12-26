# Схема: стена трёх размеров, пол, потолок; слом даёт одну; вне постройки красный текст; на постройке окно
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-260}; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; sleep .35; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
at(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; }
for k in "physblock purge" "kill @e[type=item]" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 105.5 180 10" "item replace entity @s hotbar.0 with $A:contraption_diagram 9" "fill 100 141 102 102 143 102 oak_planks" "fill 104 141 102 105 142 102 oak_planks" "setblock 107 141 102 oak_planks" "fill 103 145 104 106 145 107 oak_planks"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep .8
at 101.5 142.5 103; b right; at 105 142 103; b right; at 107.5 141.5 103; b right; at 104.5 141 103.6; b right; at 104.5 145 104.4; b right
at 104 142.3 102; sleep .3; shot p0; at 104.5 145 104.8; shot p1
q "tp @s 104.5 141 106.5 180 10" >/dev/null; q "gamemode survival @s" >/dev/null; q "clear @s" >/dev/null; sleep .4; ./c.sh key 5 tap >/dev/null
at 102 142 103; b right; sleep .3; shot p2; ./c.sh ui | cut -c1-200
b left; sleep .8; echo "выпало: $(q 'execute as @e[type=item] run data get entity @s Item' 400)"; echo "инвентарь: $(q 'clear @s minecraft:stick 0') / $(q "clear @s $A:contraption_diagram 0")"
q "execute if blocks 100 141 103 102 143 103 100 141 109 all"
# постройка: платформа со стеной и листом
for k in "gamemode creative @s" "kill @e[type=item]" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 107.5 180 10" "fill 102 141 100 107 141 103 oak_planks" "fill 103 142 101 105 144 101 oak_planks" "item replace entity @s hotbar.0 with $A:contraption_diagram 9"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep .5; at 104.5 143.5 102; b right; q "physblock assemble 102 141 100 107 144 103"; ./c.sh key 5 tap >/dev/null; sleep 1.5; at 104.5 143.5 102; shot p3; b right; sleep 1.2; shot p4; ./c.sh ui | cut -c1-900
grep -c panicked game.out; magick p0.png p1.png p2.png +append a_.png; magick p3.png p4.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
