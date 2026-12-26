# 32: клей снизу вверх; 33: бросок пружины; 34: окно приёмника; 30: краска в мире
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep ${4:-.5}; }
for k in "physblock purge" "kill @e[type=item]" "gamemode creative @s" "clear @s" "fill 97 141 97 111 155 111 air" "physblock gravity 0" "tp @s 104.5 141 108 180 10" "fill 103 141 103 105 141 105 oak_planks" "fill 103 145 103 105 145 105 gold_block" "physblock assemble 103 141 103 105 141 105" "physblock assemble 103 145 103 105 145 105" "item replace entity @s hotbar.0 with slime_ball 4"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep 1.2
rc 104.5 142 105.3; shot a0; rc 104.5 145 105.3 0; shot a1; sleep .4; shot a2; sleep 1.6; shot a3; echo "тел после клея (1): $(q "physblock info" 300)"
q "physblock gravity 11" >/dev/null; q "physblock purge" >/dev/null
# приёмник и краска
for k in "fill 97 141 97 111 155 111 air" "setblock 104 141 105 $A:modulating_linked_receiver[facing=up]" "setblock 101 141 105 $A:white_envelope" "item replace entity @s hotbar.0 with red_dye 4"; do q "$k" >/dev/null; done; sleep .4
rc 101.5 141.8 106; echo "красная: $(q "execute if block 101 141 105 $A:red_envelope")"; ./c.sh key 5 tap >/dev/null; sleep .2; rc 104.5 141.15 105.5; sleep .4; shot a4; ./c.sh ui | cut -c1-120; ./c.sh key escape tap >/dev/null; sleep .4
# бросок пружины с высоты
q "advancement revoke @s only $A:must_come_up"; q "setblock 104 300 104 glass" >/dev/null; q "tp @s 104.5 301 104.5 180 85" >/dev/null; q "item replace entity @s hotbar.4 with $A:spring 2" >/dev/null; sleep 1; ./c.sh key q tap >/dev/null; q "setblock 104 300 104 air" >/dev/null; q "gamemode spectator @s" >/dev/null; sleep 7; echo "достижение: $(q "execute if entity @s[advancements={$A:must_come_up=true}]")"; q "execute as @e[type=item] run data get entity @s Pos"; shot a5
q "gamemode creative @s" >/dev/null; q "tp @s 104.5 141 108 180 10" >/dev/null
grep -c panicked game.out; magick a0.png a1.png a2.png +append a_.png; magick a3.png a4.png a5.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
