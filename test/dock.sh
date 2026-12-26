# Стыковка: выдвижение, стена, тело ↔ земля, сравнитель, передача, расстыковка
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
s(){ q "setblock $1" >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "weather clear" "time set day" "physblock purge" "gamemode creative @s" "clear @s" "fill 97 141 97 118 155 111 air" "fill 97 140 97 111 140 111 stone" "kill @e[type=item]" "tp @s 109.5 142.5 105.5 90 10"; do q "$k" >/dev/null; done; sleep 1
# Выдвижение и стена
s "104 141 109 $A:docking_connector[facing=up]"; s "104 141 108 $A:docking_connector[facing=up]"; s "104 142 108 stone"; s "103 141 109 redstone_block"; s "103 141 108 redstone_block"; sleep 1.5
echo "выдвинут: $(q "execute if block 104 141 109 $A:docking_connector[extended=true]")"; echo "у стены нет: $(q "execute if block 104 141 108 $A:docking_connector[extended=false]")"
# Земля и тело
s "104 140 105 hopper"; s "104 141 105 $A:docking_connector[facing=up]"; s "103 141 105 redstone_block"; s "105 141 105 comparator[facing=west]"; s "106 141 105 redstone_wire"
s "104 146 105 $A:docking_connector[facing=down]"; s "103 146 105 redstone_block"; s "105 146 105 iron_block"; s "104 147 105 hopper[facing=down]{Items:[{Slot:0b,id:\"minecraft:diamond\",count:10}]}"; sleep 1.2; shot d1
q "physblock assemble 103 146 105 105 147 105"; sleep 1; shot d2; sleep 3; shot d3
echo "провод: $(q "execute if block 106 141 105 redstone_wire[power=15]")"; echo "земля: $(q "data get block 104 141 105" 500)"; echo "воронка внизу: $(q "data get block 104 140 105 Items")"
for i in 1 2 3; do q "physblock info" 400 | grep -oE 'тел [^,]*'; sleep .6; done
sleep 5; echo "ещё 5 с, воронка: $(q "data get block 104 140 105 Items")"
s "103 141 105 air"; sleep 2; shot d4; echo "без сигнала, провод 15: $(q "execute if block 106 141 105 redstone_wire[power=15]")"; echo "земля: $(q "data get block 104 141 105" 500)"
grep -c panicked game.out; magick d1.png d2.png +append a_.png; magick d3.png d4.png +append b_.png; magick a_.png b_.png -append -resize 1800x d.png
