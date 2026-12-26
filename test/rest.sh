#!/bin/bash
# Долгий покой, затем лебёдка отпускает: снимки и журнал точек
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-160; }
./rope.sh; q "clear @s" >/dev/null; ./c.sh key f1 tap >/dev/null; ./c.sh camera pose 118 141 98 45 25 >/dev/null
sleep ${1:-20}; ./c.sh screenshot $P/q0.png >/dev/null; q "setblock 107 141 104 create:creative_motor[facing=east,rpm=p64]" >/dev/null
for i in 1 2 3; do sleep 1.5; ./c.sh screenshot $P/q$i.png >/dev/null; done; q "setblock 107 141 104 air" >/dev/null; sleep 5; ./c.sh screenshot $P/q4.png >/dev/null
magick q0.png q1.png q2.png q3.png q4.png -crop 60%x50%+0+200 +repage +append -resize 50% r.png; ./c.sh camera off >/dev/null; ./c.sh key f1 tap >/dev/null
