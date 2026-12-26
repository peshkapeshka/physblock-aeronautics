# 25: очки у железа, слизи и шерсти; 26: рука кладёт топливо, компас и снаряд; 31: деревянный прибор рукой, ручка с опорой
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-260}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
at(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .9; }
for k in "physblock purge" "kill @e[type=item]" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 105.5 180 10" "item replace entity @s armor.head with create:goggles" "setblock 102 141 102 iron_block" "setblock 104 141 102 slime_block" "setblock 106 141 102 white_wool" "setblock 100 141 104 blue_ice"; do q "$k" >/dev/null; done; ./c.sh key 5 tap >/dev/null; sleep .6
at 102.5 141.5 103; shot p0; at 104.5 141.5 103; shot p1; at 106.5 141.5 103; shot p2
# рукой: прибор и ручка
for k in "gamemode survival @s" "fill 97 141 97 118 155 111 air" "setblock 104 141 103 $A:altitude_sensor" "setblock 106 141 102 stone" "setblock 106 141 103 $A:iron_handle[facing=south]" "setblock 102 141 103 $A:directional_linked_receiver"; do echo "$(q "$k" 90)"; done; sleep .4
at 104.5 141.4 103.8; ./c.sh mouse left down >/dev/null; for i in $(seq 12); do sleep .5; [ -n "$(q "execute if block 104 141 103 air" 40 | grep пройдена)" ] && break; done; ./c.sh mouse left up >/dev/null; q "setblock 106 141 102 air" >/dev/null; q "setblock 102 140 103 air" >/dev/null; sleep 1
echo "ручка отпала: $(q "execute if block 106 141 103 air" 60)"; echo "приёмник: $(q "execute if block 102 141 103 air" 60)"; echo "лежит: $(q 'execute as @e[type=item] run data get entity @s Item.id' 500)"; echo "в сумке: $(q "data get entity @s Inventory" 500)"; q "setblock 102 140 103 stone" >/dev/null; q "gamemode creative @s" >/dev/null
grep -c panicked game.out; magick p0.png p1.png p2.png +append -resize 1800x p.png
