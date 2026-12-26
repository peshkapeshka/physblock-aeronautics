# После перезахода: пары из dock2.sh всё ещё состыкованы
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
q "tp @s 109.5 142.5 105.5 90 10" >/dev/null; sleep 2; ./c.sh screenshot f1.png >/dev/null; q "data get block 104 141 108" 400; q "physblock info" 500 | grep -o 'тел [^,]*'
q "setblock 103 141 108 air" >/dev/null; sleep 2; ./c.sh screenshot f2.png >/dev/null; q "data get block 104 141 108" 400; grep -c panicked game.out; magick f1.png f2.png +append -resize 1800x f.png
