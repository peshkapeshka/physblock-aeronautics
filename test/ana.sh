#!/bin/bash
P=${AERO_TMP:?рабочая папка}; c=$P/c.sh; T=physblock_aeronautics:analog_transmission
q(){ timeout 10 $c command "$1" >/dev/null; }
s(){ q "setblock $1"; }
q "gamemode creative @s"; q "effect clear @s"; q "item replace entity @s armor.head with create:goggles"
shot(){ # имя x y z — смотреть на блок и снять подсказку
 q "tp @s 102.5 141 101.3 0 0"; sleep 0.2; $c look-at $2 $3 $4 >/dev/null; sleep 0.8; $c screenshot $P/n_$1.png >/dev/null; }
sig(){ s "101 141 106 air"; s "101 141 105 air"; case $1 in 0) ;; 15) s "101 141 105 redstone_block";; *) s "101 141 105 comparator[facing=south]"; s "101 141 106 composter[level=$1]";; esac; sleep 0.8; }
base(){ q "fill 97 141 97 111 150 111 air"; s "101 141 104 $T[axis=x]"; s "101 142 104 create:cogwheel[axis=x]"; }
base; s "100 141 104 create:creative_motor[facing=east,rpm=p32]"; s "102 142 104 create:speedometer[facing=up,axis_along_first=true]"
for v in 0 3 8 15; do sig $v; shot f$v 102.5 142.5 104.2; done
base; s "100 142 104 create:creative_motor[facing=east,rpm=p32]"; s "102 141 104 create:speedometer[facing=up,axis_along_first=true]"
sig 8; shot r8 102.5 141.5 104.2
s "100 142 104 create:creative_motor[facing=east,rpm=p256]"; sleep 0.8; shot fast 102.5 141.5 104.2; shot fasttip 101.5 141.5 104.1
cd $P; python3 -I - <<X
from PIL import Image
n=['f0','f3','f8','f15','r8','fast','fasttip']; o=Image.new('RGB',(1600,760))
for i,k in enumerate(n):
    im=Image.open('$P/n_%s.png'%k).convert('RGB'); w,h=im.size; im=im.crop((w//2-80,h//2-150,w//2+470,h//2+150)); im=im.resize((400,218)) if i<4 else im.resize((533,291)); o.paste(im,((i*400,0) if i<4 else ((i-4)*533,230)))
o.save('$P/n.png')
X
