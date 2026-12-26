#!/bin/bash
# Обводка на летящей плите: несколько кадров подряд, рамка должна лежать на блоке
P=${AERO_TMP:?рабочая папка}; cd $P
sed 's/^python3 - .*/false <<'"'P'"'/; s/^\.\/c\.sh screenshot.*/for i in 1 2 3 4; do .\/c.sh screenshot $P\/o$i.png >\/dev\/null; done/' ride.sh > ride2.sh; sed -i 's/-90 25"/-90 50"/' ride2.sh; bash ride2.sh ${1:-20}
./c.sh command "forceload remove all" >/dev/null
magick o1.png o2.png o3.png o4.png -gravity center -crop 420x420+0+0 +repage +append o.png
