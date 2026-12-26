# 20: вантуз и обрыв верёвки дальше 64 блоков; 2: вкладка
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
for k in "physblock purge" "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "clear @s" "gamemode creative @s" "tp @s 104.5 141 108.5 180 10" "setblock 104 142 103 stone" "item replace entity @s hotbar.0 with $A:plunger_launcher"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep .8
./c.sh look-at 104.5 142.5 104 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep 1.2; ./c.sh screenshot r0.png >/dev/null; q "execute if entity @e[type=!player,type=!item,distance=..10]"
q "gamemode spectator @s" >/dev/null; q "tp @s 104.5 142 150.5 180 0" >/dev/null; sleep 1.2;  echo "46: $(q "execute positioned 104.5 142.5 104 if entity @e[type=!player,type=!item,distance=..6]")"
q "tp @s 104.5 142 175.5 180 0" >/dev/null; sleep 1.5; echo "71: $(q "execute positioned 104.5 142.5 104 if entity @e[type=!player,type=!item,distance=..6]")"
q "tp @s 104.5 141 108.5 180 10" >/dev/null; q "gamemode creative @s" >/dev/null; sleep .8; ./c.sh screenshot r1.png >/dev/null; magick r0.png r1.png +append -resize 1700x p.png
