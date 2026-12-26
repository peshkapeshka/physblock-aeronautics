# Вантуз: лёгкие постройки съезжаются; баллон с воздухом; сломанный блок отпускает; дальше 64 блоков рвётся
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-300}; }
b(){ ./c.sh mouse $1 down >/dev/null; sleep .1; ./c.sh mouse $1 up >/dev/null; }
shot(){ ./c.sh screenshot $P/$1.png >/dev/null; }
for k in "physblock purge" "fill 97 141 97 118 155 111 air" "gamemode survival @s" "clear @s" "tp @s 104.5 141 109.5 180 10" "item replace entity @s hotbar.0 with physblock_aeronautics:plunger_launcher" "item replace entity @s armor.chest with create:copper_backtank[create:banktank_air=900]" "fill 98 141 101 101 141 104 blue_ice" "fill 107 141 101 110 141 104 blue_ice" "physblock assemble 98 141 101 101 141 104" "physblock assemble 107 141 101 110 141 104"; do q "$k" >/dev/null; done; ./c.sh key 1 tap >/dev/null; sleep 1.2
echo "баллон до: $(q "data get entity @s equipment.chest")"
./c.sh look-at 101 141.5 105 >/dev/null; sleep .4; b right; sleep 1.1
./c.sh look-at 108 141.5 105 >/dev/null; sleep .4; b right; sleep .4; ./c.sh look-at 104.5 141.5 104 >/dev/null; sleep .2; shot p0; sleep 1; shot p1; sleep 2; shot p2
echo "баллон после: $(q "data get entity @s equipment.chest")"; echo "установка: $(q "data get entity @s SelectedItem" 200)"
# блок мира под вантузом сломали
q "physblock purge" >/dev/null; q "setblock 101 141 103 white_wool" >/dev/null; q "setblock 107 141 103 oak_planks" >/dev/null; sleep .5
./c.sh look-at 101.5 141.5 104 >/dev/null; sleep .4; b right; sleep 1.1; ./c.sh look-at 107.5 141.5 104 >/dev/null; sleep .4; b right; sleep .5; ./c.sh look-at 104.5 141.5 104 >/dev/null; sleep .3; shot p3
q "setblock 101 141 103 air" >/dev/null; sleep .8; shot p4
grep -c panicked game.out; magick p0.png p1.png p2.png +append a_.png; magick p3.png p4.png +append b_.png; magick a_.png b_.png -append -resize 1800x p.png
