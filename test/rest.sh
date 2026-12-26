# 33 достижение; 20 обрыв дальше 64; 31 приёмник без опоры; 6 полный сундук
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
rc(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; }
q "gamemode creative @s" >/dev/null; bash toss.sh | head -1
for k in "physblock purge" "fill 97 141 97 111 155 111 air" "tp @s 104.5 141 108.5 180 10" "setblock 102 141 104 stone" "setblock 102 142 104 $A:directional_linked_receiver[facing=up]" "setblock 104 141 103 stone" "item replace entity @s hotbar.0 with $A:plunger_launcher"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep .8
q "setblock 102 141 104 air" >/dev/null; sleep .5; echo "приёмник отпал: $(q "execute if block 102 142 104 air")"
rc 104.5 141.5 104; sleep 1; ./c.sh screenshot r0.png >/dev/null; q "setblock 104 140 170 glass" >/dev/null; q "tp @s 104.5 141 170.5 180 0" >/dev/null; q "setblock 104 140 170 glass" >/dev/null; sleep 1.5; q "tp @s 104.5 141 108.5 180 10" >/dev/null; sleep 1; ./c.sh look-at 104.5 141.5 104 >/dev/null; sleep .3; ./c.sh screenshot r1.png >/dev/null; q "setblock 104 140 170 air" >/dev/null
# полный сундук
for k in "fill 97 141 97 111 155 111 air" "kill @e[type=item]" "setblock 104 143 108 $A:borehead_bearing[facing=north,axis_along_first=true]" "fill 100 141 101 108 147 105 stone" "setblock 104 143 107 chest" "setblock 103 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 105 143 107 $A:rockcutting_wheel[facing=north,axis_along_first=true]" "setblock 104 143 106 $A:rockcutting_wheel[facing=north,axis_along_first=true]"; do q "$k" >/dev/null; done
for i in $(seq 0 26); do q "item replace block 104 143 107 container.$i with dirt 64" >/dev/null; done; q "tp @s 108.5 143 109 60 5" >/dev/null
q "setblock 103 143 108 create:creative_motor[facing=east,rpm=p128]" >/dev/null; sleep 9; ./c.sh look-at 104.5 143.5 108.5 >/dev/null; sleep .6; ./c.sh screenshot r2.png >/dev/null
echo "голова: $(q "data get block 104 143 108" 500)"; echo "тел: $(q "physblock info" 400)"; echo "на земле: $(q "execute if entity @e[type=item]")"
grep -c panicked game.out; magick r0.png r1.png r2.png +append -resize 1900x p.png
