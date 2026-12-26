#!/bin/bash
# Прыжки на плите, летящей со скоростью $1 м/с: x игрока должен расти ровно и в прыжке, y — возвращаться к 201
P=${AERO_TMP:?рабочая папка}; cd $P
q(){ timeout 10 ./c.sh command "$1" | sed 's/.*"chat":\[\(.*\)\],"ok.*/\1/' | cut -c1-${2:-160}; }
pos(){ ./c.sh command "data get entity @s Pos" | grep -oE '[-0-9.]+d' | tr -d d | tr '\n' ' '; }
q "physblock purge" >/dev/null; q "gamemode creative @s" >/dev/null; q "gamerule minecraft:immediate_respawn true" >/dev/null
q "forceload add 58 98 70 108" >/dev/null; sleep .8; q "fill 58 199 98 70 203 108 air" >/dev/null; q "fill 60 200 100 66 200 106 stone"; q "tp @s 63.5 201 103.5 -90 25" >/dev/null; sleep .8; q "gamemode survival @s">/dev/null; sleep .3
q "physblock gravity 0" >/dev/null; q "physblock assemble 60 200 100 66 200 106"; sleep .8; q "physblock push ${1:-10} 0 0"
python3 - ${2:-8} <<'P'
import subprocess,time,re,sys
def c(*a): return subprocess.run(['./c.sh',*a],capture_output=True,text=True).stdout
t0=time.time(); last=None
for i in range(int(sys.argv[1])*4):
    if i%8==2: c('key','space','down')
    if i%8==3: c('key','space','up')
    m=re.findall(r'(-?[\d.]+)d',c('command','data get entity @s Pos')); t=time.time()-t0
    if len(m)<3: continue
    x,y=float(m[0]),float(m[1]); v='' if last is None else f'{(x-last[1])/(t-last[0]):6.1f} м/с'
    print(f'{t:5.2f} x={x:8.2f} y={y:7.2f} {v}'); last=(t,x); time.sleep(.12)
P
./c.sh screenshot $P/ride.png >/dev/null; q "gamemode creative @s" >/dev/null; q "physblock gravity 11" >/dev/null
