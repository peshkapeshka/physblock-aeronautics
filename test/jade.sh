# Jade и мобы на постройке
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" >/dev/null; }
shot(){ ./c.sh look-at $1 $2 $3 >/dev/null; sleep .8; ./c.sh screenshot $P/$4.png >/dev/null; }
for k in "physblock purge" "fill 97 141 97 112 150 111 air" "tp @s 104.5 141 105 180 10" "fill 102 141 100 107 141 103 oak_planks" "fill 103 142 100 105 144 100 oak_planks" "setblock 107 142 102 chest" "item replace block 107 142 102 container.0 with diamond 5" "setblock 102 142 102 furnace" "item replace entity @s hotbar.0 with physblock_aeronautics:contraption_diagram"; do q "$k"; done; ./c.sh key 1 tap >/dev/null; sleep .5
./c.sh look-at 104.5 143.5 101 >/dev/null; sleep .3; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; q "physblock assemble 102 141 100 107 144 103"; ./c.sh key 5 tap >/dev/null
q "summon zombie 105.7 142 102.5 {NoAI:1b,Rotation:[90f,0f],equipment:{head:{id:\"diamond_helmet\"},mainhand:{id:\"iron_sword\"}}}"; q "summon pig 103.2 142 102.6 {NoAI:1b}"; sleep 1.5
shot 107.5 142.4 102.9 a1; shot 102.5 142.5 102.9 a2; shot 104.5 141.5 104 a3; shot 109 140.9 106 a4
q "tp @s 104.5 141 105 180 0"; sleep .5; ./c.sh look-at 104.5 144.2 101 >/dev/null; sleep .4; ./c.sh mouse right down >/dev/null; sleep .1; ./c.sh mouse right up >/dev/null; sleep 1.2; ./c.sh screenshot $P/a5.png >/dev/null
