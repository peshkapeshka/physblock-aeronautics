# Палку даёт воронка; вкладка творческого режима; W на предмете Create и на предмете аддона
P=${AERO_TMP:?рабочая папка}; cd $P; A=physblock_aeronautics
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
c() { ./c.sh "$@" >/dev/null; sleep 0.5; }
q "setblock 103 143 104 hopper[facing=east]{Items:[{Slot:0b,id:\"minecraft:stick\",count:2}]}" >/dev/null; sleep 6; q "data get block 104 141 104 Items" 300
q "clear @s" >/dev/null; q "gamemode survival @s" >/dev/null; q "item replace entity @s hotbar.4 with create:mechanical_press" >/dev/null; q "item replace entity @s hotbar.5 with $A:auger_shaft" >/dev/null; sleep .3
./c.sh screen >/dev/null; c open-inventory; W=$(./c.sh ui | grep -oE '"gui_size":\[[0-9.]+,[0-9.]+' | grep -oE '[0-9.]+,[0-9.]+'); X=${W%,*}; Y=${W#*,}; X=${X%.*}; Y=${Y%.*}; echo "окно $X x $Y"
for i in 4 5; do ./c.sh scroll-at $(((X-176)/2+8+i*18+8)) $(((Y-166)/2+142+8)) 0 >/dev/null; sleep .3; ./c.sh key w down >/dev/null; sleep .5; ./c.sh screenshot w$i.png >/dev/null; sleep 1.3; ./c.sh key w up >/dev/null; sleep .5; ./c.sh screenshot v$i.png >/dev/null; done
c key escape tap; c key escape tap; q "gamemode creative @s" >/dev/null; ./c.sh ui | cut -c1-120; ./c.sh key e tap >/dev/null; sleep .7; ./c.sh screenshot t0.png >/dev/null; ./c.sh screen | head -c 1500
magick w4.png v4.png +append a_.png; magick w5.png v5.png +append b_.png; magick a_.png b_.png -append -resize 1500x p.png
