# Вантуз: два выстрела по двум постройкам — тянутся друг к другу; Shift сбрасывает; удар сбивает; баллон расходует воздух
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "physblock purge" "gamemode survival @s" "clear @s" "fill 97 141 97 118 155 111 air" "tp @s 104.5 141 109.5 180 10" "item replace entity @s hotbar.0 with physblock_aeronautics:plunger_launcher" "setblock 101 141 103 gold_block" "setblock 107 141 103 iron_block" "physblock assemble 101 141 103 101 141 103" "physblock assemble 107 141 103 107 141 103"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep 1.2
./c.sh look-at 101.5 141.5 104 >/dev/null; sleep .4; b right; sleep .25; shot p0; sleep .9
./c.sh look-at 107.5 141.5 104 >/dev/null; sleep .4; b right; sleep .5; ./c.sh look-at 104.5 141.5 104 >/dev/null; sleep .2; shot p1; sleep 1.5; shot p2; sleep 2; shot p3
echo "износ без баллона: $(q "data get entity @s SelectedItem" 200)"
# сброс Shift+ПКМ
./c.sh key lshift down >/dev/null; sleep .2; b right; sleep .2; ./c.sh key lshift up >/dev/null; sleep .8; shot p4
# баллон
q "item replace entity @s armor.chest with create:copper_backtank" >/dev/null; q "data get entity @s equipment.chest"; sleep .5
./c.sh look-at 104.5 141 100 >/dev/null; sleep .4; b right; sleep 1; echo "после выстрела: $(q "data get entity @s equipment.chest")"; echo "установка: $(q "data get entity @s SelectedItem" 200)"; shot p5
grep -c panicked game.out; magick p0.png p1.png p2.png +append a_.png; magick p3.png p4.png p5.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
