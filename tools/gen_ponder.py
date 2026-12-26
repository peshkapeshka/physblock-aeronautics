#!/usr/bin/env python3
"""Переводит обучающие сцены (Ponder) Simulated, Aeronautics и Offroad (код MIT) в файлы сцен physblock.

    java PHYSBLOCK/tools/PonderSourceIr.java src.zip 'AirPressureScenes::*' … > ir.json
    python3 -I tools/gen_ponder.py UPSTREAM PHYSBLOCK ir.json [--write] [-v]

Построение сцены исполняется тем же вычислителем, что physblock собирает сцены Create
(PHYSBLOCK/tools/gen_ponder_scenes.py). Здесь добавлено то, чего у Create нет: плавные движения,
раскрутка винтов и буровых голов, потоки воздуха, верёвки, параллельные последовательности. В
формате сцен physblock их нет, поэтому каждое раскладывается по тикам в обычные `move`, `turn` и
`box`. Шаблоны (.nbt) и тексты остаются в официальных jar: сцена на них только ссылается, отсюда
читаются лишь размеры и состояния блоков. Всё, что показать нечем (стрелки приборов, высота
камеры), печатается списком «пропущено», молча ничего не теряется.
"""
import traceback, collections, itertools, json, math, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UP, PHYS = Path(sys.argv[1]), Path(sys.argv[2])
sys.path.insert(0, str(PHYS / 'tools'))
import gen_ponder_scenes as g                                                    # noqa: E402
from gen_ponder_scenes import Compiler, Dir, Lambda, Link, Obj, Pos, Rec, Sel, Stack, State, StateFn, Static, Unknown, Vec, lerpable  # noqa: E402

MOD = 'physblock_aeronautics'
OUT = ROOT / 'assets' / MOD / 'ponder'
BLOCKS = ROOT / 'assets' / MOD / 'blockstates'
#: Сколько после конца сцены ещё крутится то, что в оригинале крутится вечно.
AFTER = 600
#: Раз в сколько тиков обновляются струйки воздуха за винтом.
PUFF = 10

# ------------------------------------------------------------------ плавности (SmoothMovementUtils)
EASE = {
    'linear': lambda t: t,
    'cubicSmoothing': lambda t: t * t * (3 - 2 * t),
    'quinticSmoothing': lambda t: t ** 3 * (10 - 3 * t * (5 - 2 * t)),
    'quadraticJump': lambda t: 4 * t * (1 - t),
    'quadraticRise': lambda t: t * t,
    'quadraticRiseDual': lambda t: t * (2 - t),
    'quadraticRiseInOut': lambda t: 2 * t * t if t < .5 else 2 * t * (2 - t) - 1,
    'quadraticRiseOut': lambda t: t * (2 - t),
    'elasticOut': lambda t: 2 ** (-10 * t) * math.sin((t * 10 - .75) * 2 * math.pi / 3) + 1,
    'softElasticOut': lambda t: 2 * t if t < .5 else 2 ** (-10 * t) * math.sin((t * (t + 1) ** 5 - .75) * 2 * math.pi / 3) + 1,
    'cubicRise': lambda t: t ** 3,
}


def asymptotic(k): return lambda t: (t * k + math.exp(-t * k) - 1) / (k + math.exp(-k) - 1)


# ------------------------------------------------------------------ имена
def owned(ns, path):
    """Чей это блок: часть оригинала physblock уже держит под родными именами, остальное — аддон."""
    for kind in ('block', 'item'):
        if (PHYS / 'data' / ns / 'horizon' / kind / f'{path}.json').exists(): return f'{ns}:{path}'
    return f'{MOD}:{path}'


#: В шаблонах есть и то, чего в самих модах давно нет.
GONE = {'simulated:stirling_engine': f'{MOD}:red_portable_engine', 'simulated:phantom_sail': f'{MOD}:white_symmetric_sail',
        'simulated:wooden_wing': 'create:white_sail', 'aeronautics:levitite_blend': f'{MOD}:levitite_blend'}
CONST = {'HOT_AIR_BURNER': 'adjustable_burner', 'WHITE_ENVELOPE_BLOCK': 'white_envelope', 'BOREHEAD_BEARING': 'borehead_bearing'}


def ours(id):
    if id in GONE: return GONE[id]
    ns, path = id.split(':')
    return owned(ns, path) if ns in ('simulated', 'aeronautics', 'offroad') else id


_props = {}


def props_of(id):
    """Свойства нашего блока и их значения — из его же blockstates."""
    if id not in _props:
        f = BLOCKS / (id.split(':')[1] + '.json')
        out = collections.defaultdict(set)
        if id.startswith(MOD) and f.exists():
            d = json.loads(f.read_text())
            for key in d.get('variants', {}):
                for pair in filter(None, key.split(',')): k, v = pair.split('='); out[k].add(v)
            for part in d.get('multipart', []):
                w = part.get('when', {})
                for cond in w.get('OR', w.get('AND', [w])):
                    for k, v in cond.items(): out[k] |= set(str(v).split('|'))
        _props[id] = out
    return _props[id]


# ------------------------------------------------------------------ последовательности
class Seq:
    """Одна дорожка времени: главная сцена или последовательность планировщика."""
    def __init__(s): s.items = []; s.time = 0
    def add(s, op): s.items.append(('op', op))
    def idle(s, n): s.items.append(('idle', n)); s.time += n
    def sync(s, k): s.items.append(('sync', k))


def box3(o): return [*o['lo']], [*o['hi']]
def plus(a, b, k=1.): return [p + q * k for p, q in zip(a, b)]


class Aero(Compiler):
    def __init__(s, ir, names, langs):
        super().__init__(ir, names, None, {})
        s.langs = langs
        s.skipped = collections.Counter()
        s.warnings = []

    # -------------------------------------------------------------- сцена целиком
    def compile(s, method, ns, template, extra=()):
        s.ns = ns
        s.ops = []; s.links = 0; s.text = 0; s.title = None; s.scale = 1.; s.y = 0.; s.shadow = True; s.rand = 12345
        s.cls = method.split('::')[0]
        s.nbt = g.nbt((UP / ns / 'common/src/main/resources/assets' / ns / 'ponder' / f'{template}.nbt').read_bytes())
        s.size = s.nbt['size']; s.plate = [0, 0, s.size[0]]
        s.main = s.cur = Seq(); s.owner = {}; s.ropes = 0
        s.blocks = {tuple(b['pos']): s.nbt['palette'][b['state']] for b in s.nbt['blocks']}
        s.free = None
        s.repaint(set(s.blocks))
        b, u = Rec([], 'scene'), Static('util')
        b.seq = s.main
        s.invoke(s.cls, method.split('::')[1], [b, u, *extra])
        steps = s.flatten()
        return {'id': s.title, 'template': f'{ns}:ponder/{template}.nbt', 'plate': s.plate,
                **({'scale': s.enc(s.scale)} if s.scale != 1 else {}), **({'y': s.enc(s.y)} if s.y else {}),
                **({} if s.shadow else {'shadow': False}), 'lang': ns, 'steps': steps}

    def repaint(s, cells):
        """Блоки шаблона под именами оригинала меняются на наши: состояние и скорость валов."""
        by, speed = collections.defaultdict(set), collections.defaultdict(set)
        for b in s.nbt['blocks']:
            p = tuple(b['pos'])
            old = s.nbt['palette'][b['state']]
            new = ours(old['Name'])
            if p not in cells or new == old['Name']: continue
            by[s.convert(new, old.get('Properties', {})).json()].add(p)
            v = b.get('nbt', {}).get('Speed')
            if v: speed[v].add(p)
        for st, c in sorted(by.items()): s.emit('change', cells=Sel(c), state=st)
        for v, c in sorted(speed.items()): s.emit('speed', cells=Sel(c), rpm=float(v))

    def convert(s, id, props):
        have = props_of(id)
        out = {}
        if 'axis' in have and 'facing' in props and 'facing' not in have:       # старый вид паруса в шаблонах
            props = {'axis': {'up': 'y', 'down': 'y', 'north': 'z', 'south': 'z'}.get(props['facing'], 'x')}
        if id.endswith(':adjustable_burner') and props.get('variant') == 'soul_fire': props = {**props, 'variant': 'soulful'}
        for k, v in props.items():
            v = str(v)
            if not id.startswith(MOD) or v in have.get(k, ()) or have.get(k, {''}) <= {'true', 'false'} or k == 'section': out[k] = v
            elif k in have: s.warn(f'{id}: {k}={v} нет среди {sorted(have[k])}')
            elif k not in ('waterlogged', 'level'): s.warn(f'{id}: нет свойства {k}')
        return State(id, out)

    def warn(s, t):
        t = f'{s.title}: {t}'
        if t not in s.warnings: s.warnings.append(t)

    def skip(s, what): s.skipped[what] += 1

    def ours_at(s, p):
        n = s.blocks.get(tuple(p), {}).get('Name', '')
        return n if n.split(':')[0] in ('simulated', 'aeronautics', 'offroad') else None

    # -------------------------------------------------------------- запись шагов
    def emit(s, do, **kw):
        if do == 'wait': s.cur.idle(int(kw['ticks'])); return None
        op = {'do': do, **{k: s.enc(v) for k, v in kw.items() if v is not None}}
        s.cur.add(op); s.owner[id(op)] = s.cur
        return op

    def raw(s, do, **kw):
        if isinstance(kw.get('fn'), Lambda): f = kw['fn']; kw['fn'] = lambda x: s.apply(f, [x])
        op = {'do': '_' + do, **kw}
        s.cur.add(op); s.owner[id(op)] = s.cur
        return op

    def schedule(s, seqs):
        """SceneScheduler.run: дорожки сливаются по времени, `sync` ждёт всех, кто назвал тот же ключ."""
        at = [0] * len(seqs); i = [0] * len(seqs); out = []; wait = {}
        users = collections.defaultdict(set)
        for n, q in enumerate(seqs):
            for kind, v in q.items:
                if kind == 'sync': users[repr(v)].add(n)
        while any(i[n] < len(q.items) for n, q in enumerate(seqs)):
            moved = False
            for n, q in enumerate(seqs):
                while i[n] < len(q.items) and n not in wait:
                    kind, v = q.items[i[n]]; i[n] += 1; moved = True
                    if kind == 'idle': at[n] += v
                    elif kind == 'op': out.append((at[n], n, v))
                    else: wait[n] = repr(v)
            for key in set(wait.values()):
                here = {n for n, k in wait.items() if k == key}
                if here >= users[key]:
                    t = max(at[n] for n in here); moved = True
                    for n in here: at[n] = t; del wait[n]
            if not moved: raise Unknown('sequence deadlock')
        out.sort(key=lambda x: (x[0], x[1]))
        t = 0
        for when, _, op in out:
            if when > t: s.main.idle(when - t); t = when
            s.main.add(op); s.owner[id(op)] = s.main
        if at and max(at) > t: s.main.idle(max(at) - t)

    # -------------------------------------------------------------- раскладка по тикам
    def flatten(s):
        t = 0; tl = []
        for kind, v in s.main.items:
            if kind == 'idle': t += v
            else: tl.append((t, v))
        end = t
        born, gone = {}, {}
        for t, op in tl:
            if 'as' in op: born.setdefault(op['as'], t)
            if op['do'] == 'hide' and 'link' in op: gone.setdefault(op['link'], t + 20)
            if op['do'] == '_rope':
                for l in op['links']: born[l] = t
        # 1. движения: у каждой секции одна сумма приращений на тик
        s.puffs = []
        delta = collections.defaultdict(lambda: collections.defaultdict(lambda: [0., 0., 0.]))
        cuts = collections.defaultdict(set)
        forever = collections.defaultdict(dict)

        def push(link, kind, t, v):
            if link not in born: return
            if t < born[link] or t > gone.get(link, 1 << 30): return
            d = delta[link, kind][t]
            for i in range(3): d[i] += v[i]
        out = []
        last = end + AFTER
        for t, op in tl:
            do = op['do']
            if do in ('move', 'turn'):
                n = op.get('ticks', 0)
                if n:
                    for k in range(n): push(op['link'], do, t + k, [c / n for c in op['by']])
                else: cuts[op['link'], do].add(t); out.append((t, 0, op))
            elif do == '_ease':
                f, n = op['fn'], op['ticks']
                if not n: cuts[op['link'], op['kind']].add(t); out.append((t, 0, {'do': op['kind'], 'link': op['link'], 'by': s.enc(Vec(op['by']))}))
                for k in range(n): push(op['link'], op['kind'], t + k, [c * (f((k + 1) / n) - f(k / n)) for c in op['by']])
            elif do in ('_prop', '_bore', '_ropemove'): pass
            elif do[0] != '_': out.append((t, 0, op))
        for t, op in tl:
            if op['do'] == '_prop': s.propeller(t, op, tl, last, push, out)
            if op['do'] == '_bore': s.borehead(t, op, tl, last, push)
            if op['do'] == '_rope': s.rope(t, op, tl, push, out)
        # где секция в каждый тик — для рамок, частиц и попугаев, которые её сопровождают
        where = {}

        def track(link, kind, t):
            if (link, kind) not in where:
                v, o = [], [0., 0., 0.]
                inst = collections.defaultdict(lambda: [0., 0., 0.])
                for a, _, q in out:
                    if q['do'] == kind and q['link'] == link and not q.get('ticks'): inst[a] = plus(inst[a], q['by'])
                d = delta.get((link, kind), {})
                for k in range(last + 1):
                    if k in inst: o = plus(o, inst[k])
                    if k in d: o = plus(o, d[k])
                    v.append(o)
                where[link, kind] = v
            return where[link, kind][max(0, min(t, last))]
        for t, op in tl:
            if op['do'] == '_lock':
                op['pivot'] = next((o['at'] for _, o in tl if o['do'] == 'pivot' and o['link'] == op['link']), op['pivot'])
                s.lock(t, op, track, push)
        for (link, kind), d in delta.items():
            eps = .012 if kind == 'move' else .4
            for t, by, n in chunks(d, cuts[link, kind], eps):
                out.append((t, 1, {'do': kind, 'link': link, 'by': s.enc(Vec(by)), 'ticks': n}))
        offset = lambda link, t: track(link, 'move', t) if link is not None else [0., 0., 0.]
        where.clear()
        for p in s.puffs: s.puff(*p, offset, out)
        for t, op in tl:
            f = {'_chase': s.chase, '_air': s.air, '_grow': s.grow, '_obb': s.obb, '_wind': s.wind, '_blow': s.blow}.get(op['do'])
            if f: f(t, op, tl, end, offset, out)
        for t, op in tl:
            if op['do'] == 'restore': s.repainted(t, op, out)
        # 3. время обратно в ожидания
        if not any(o['do'] == 'finish' for _, _, o in out): out.append((end, 2, {'do': 'finish'}))
        out.sort(key=lambda x: (x[0], x[1]))
        steps, now = [], 0
        for t, _, op in out:
            t = min(t, max(end, now)) if op['do'] != 'turn' else t
            if t > now: steps.append({'do': 'wait', 'ticks': t - now}); now = t
            steps.append(op)
        if end > now: steps.append({'do': 'wait', 'ticks': end - now})
        return steps

    def repainted(s, t, op, out):
        cells = set()
        for a in op['cells']: cells |= g.cube(a[:3], a[3:])
        keep, s.cur = s.cur, Seq()
        s.repaint(cells)
        for _, o in s.cur.items: out.append((t, .5, o))
        s.cur = keep

    # PropellerRotateInstruction, ChangePropellerRotateInstruction
    def propeller(s, t0, op, tl, last, push, out):
        me = op['obj']
        links = {op['link']: 0.} if op['link'] else {}
        axis = [abs(c) for c in op['dir'].v]; sign = 1
        goal, sails = op['rpm'] * .3, op['sails']
        speed = angle = 0.
        ev = collections.defaultdict(list)
        for t, o in tl:
            if o['do'] == '_change' and o['obj'] is me: ev[t].append(o)
        stop = None; puff = None
        for t in range(t0, last):
            for o in ev[t]:
                if o['what'] == 'add':
                    links[o['link']] = 0.; push(o['link'], 'turn', t, [a * angle for a in axis])
                elif o['what'] == 'rate': goal = o['rpm'] * .3
                elif o['what'] == 'particles': puff = o
                elif o['what'] == 'quiet': puff = None
                elif o['what'] == 'stop': stop = (t, o['ticks'], angle, speed)
            if stop:
                n = t - stop[0]
                if stop[1] <= 0 or abs(stop[3]) < 1e-3: break
                new, done = slowdown(stop[2], stop[3], stop[1], n + 1)
                speed = new - angle
            else:
                speed += (goal - speed) * .4 / math.sqrt(sails); new = angle + speed; done = False
            for l in links: push(l, 'turn', t, [a * (new - angle) for a in axis])
            angle = new
            if puff and (t - t0) % PUFF == 0 and t < last - AFTER and abs(speed) > .5:
                k = speed / .3 * puff['speed'] / 200
                s.puffs.append((t, puff.get('at') or op['pos'], puff['link'], op['dir'], k, puff['radius'], puff['amount'] * abs(speed) / .3 / 10))
            if done: break

    def puff(s, t, pos, link, d, v, radius, amount, offset, out):
        """Воздух винта: струйки из диска радиусом `radius` (своих частиц у сцены physblock нет)."""
        n = max(1, min(4, round(radius)))
        axis = [abs(c) for c in d.v].index(1); o = offset(link, t)
        for i in range(n):
            s.rand = (s.rand * 1103515245 + 12345) % 2 ** 31
            a, r = (s.rand >> 8) % 360, radius * math.sqrt((i + .5) / n) * .9
            side = [math.cos(math.radians(a)) * r, math.sin(math.radians(a)) * r]
            p = [c + .5 + q for c, q in zip(pos, o)]
            for k in range(3):
                if k != axis: p[k] += side.pop()
            out.append((t, 1, {'do': 'particles', 'at': s.enc(Vec(p)), 'kind': {'type': 'create:air'}, 'spread': True, 'n': s.enc(round(min(amount, 3.) / n, 2)),
                               'motion': s.enc(Vec(c * v for c in d.v)), 'ticks': PUFF}))

    # ChangeBoreheadAndContraptionSpeedInstruction
    def borehead(s, t0, op, tl, last, push):
        axis = [1. if a == op['axis'] else 0. for a in 'XYZ']
        goal = op['rpm'] * .3 / 4; rs = 0.; angle = 0.; halt = forced = None
        for t in range(t0, last):
            for a, o in tl:
                if a == t and o['do'] == '_borestop' and o['obj'] is op['obj']: goal = 0; halt = t; forced = o['forced']
            if goal: rs += (goal - rs) / 50
            else:
                rs += (0 - rs) / 10
                if abs(rs) <= .05: rs = 0.
            if halt is not None and (forced or rs == 0): break
            push(op['link'], 'turn', t, [c * rs for c in axis]); angle += rs
        if halt is not None:                      # голова дорабатывает до исходного положения
            rest = -math.fmod(angle, 360.)
            if abs(rest) > 180: rest -= math.copysign(360, rest)
            if op.get('home') and abs(rest) > .5:
                for k in range(20): push(op['link'], 'turn', t + k, [c * rest * (EASE['cubicSmoothing']((k + 1) / 20) - EASE['cubicSmoothing'](k / 20)) for c in axis])

    # ChaseAABBWithLinkInstruction
    def chase(s, t0, op, tl, end, offset, out):
        lo, hi = op['box']; was = None
        n = op['ticks']
        for k in range(0, n):
            o = offset(op['link'], t0 + k)
            if was is not None and max(abs(p - q) for p, q in zip(o, was)) < .02: continue
            if was is not None and k % 2 and k + 1 < n: continue
            was = o
            out.append((t0 + k, 1, {'do': 'box', 'color': op['color'], 'slot': op['slot'], 'lo': s.enc(Vec(plus(lo, o))), 'hi': s.enc(Vec(plus(hi, o))), 'ticks': n - k}))

    # AirflowAABBInstruction: рамки-срезы, бегущие вдоль потока
    def air(s, t0, op, tl, end, offset, out):
        lo, hi = op['box']; d = op['dir'].v; i = [abs(c) for c in d].index(1); up = d[i] > 0
        length = hi[i] - lo[i]; step = op['speed'] / 20; gap = op['spacing']; n = op['ticks']
        whole = n * step; every = max(2, min(4, round(.12 / step)))
        s.ropes += 1; slot = f'air{s.ropes}'
        for k in range(1, n + 1, every):
            off = k * step
            first = math.ceil((max(off - length, 0) if op['in'] else off - length) / gap)
            top = math.floor((min(off, whole - length) if op['out'] else off) / gap)
            for j in range(first, top + 1):
                x = off - j * gap
                a, b = list(lo), list(hi)
                a[i] = b[i] = lo[i] + x if up else hi[i] - x
                out.append((t0 + k - 1, 1, {'do': 'box', 'color': op['color'], 'slot': f'{slot}.{j}', 'lo': s.enc(Vec(a)), 'hi': s.enc(Vec(b)), 'ticks': every}))

    # ChasingLineInstruction: линия растёт или переезжает, потом держится
    def grow(s, t0, op, tl, end, offset, out):
        (a0, b0), (a1, b1), n, hold, f = op['from'], op['to'], op['lerp'], op['hold'], op['fn']
        still = a0 == a1
        for k in range(1, n + 1):
            if not still and k % 2 and k < n: continue
            x = f(k / n) if n else 1.
            a, b = plus(a0, plus(a1, a0, -1), x), plus(b0, plus(b1, b0, -1), x)
            if sum((p - q) ** 2 for p, q in zip(a, b)) < 1e-4: continue
            out.append((t0 + k - 1, 1, s.stroke(op['color'], a, b, hold + 1 if k == n else 1 if still else 2, op['big'])))
        if not n: out.append((t0, 1, s.stroke(op['color'], a1, b1, hold, op['big'])))

    def stroke(s, color, a, b, n, big=False):
        return {'do': 'line', 'color': color, 'a': s.enc(Vec(a)), 'b': s.enc(Vec(b)), 'ticks': max(1, int(n)), **({'big': True} if big else {})}

    # OBBOutlineInstruction, ColoredValueSlotInstruction: повёрнутая рамка из отдельных линий
    def obb(s, t0, op, tl, end, offset, out):
        seen = {}
        for a, b in op['edges']:
            k = tuple(round(c, 3) for c in a)
            n = seen[k] = seen.get(k, -1) + 1
            out.append((t0, 1, s.stroke(op['color'], [c + n * 2e-3 for c in a], b, op['ticks'], op['big'])))

    # WindstreamInstruction: штрихи ветра
    def wind(s, t0, op, tl, end, offset, out):
        a, v, n, hold = op['at'], op['dir'], op['lerp'], op['hold']
        for k in range(1, n + 1): out.append((t0 + k - 1, 1, s.stroke(op['color'], a, plus(a, v, k / n), 1 if k < n else hold + 1)))
        for k in range(1, n):
            p = plus(a, v, k / n); out.append((t0 + n + hold + k, 1, s.stroke(op['color'], p, plus(a, v), 1)))

    # PropellerParticleSpawningInstruction
    def blow(s, t0, op, tl, end, offset, out):
        stop = min([t for t, o in tl if o['do'] == '_halt' and o['obj'] is op['obj']] + [t0 + op['ticks'], end])
        for t in range(t0, stop, PUFF):
            s.puff(t, op['pos'], op['link'], op['dir'], op['speed'] / 20, op['radius'], op['amount'], offset, out)

    # RopeStrandElement и ModifyRopeInstruction: каждое звено — секция из одного блока верёвки
    def rope(s, t0, op, tl, push, out):
        pose = dict(op['pose']); links = op['links']; path = {}
        runs = [(t, o) for t, o in tl if o['do'] == '_ropemove' and o['obj'] is op['obj']]
        stop = min([t for t, o in tl if o['do'] == '_ropeend' and o['obj'] is op['obj']] or [1 << 30])
        end = max([t + o['ticks'] for t, o in runs] or [t0]) + 1
        now = None
        for t in range(t0, min(end, stop)):
            for a, o in runs:
                if a == t: now = (t, o, dict(pose))
            if now and t < now[0] + now[1]['ticks']:
                a, o, was = now; x = o['fn']((t - a + 1) / o['ticks'])
                for k, v in o['to'].items():
                    pose[k] = Vec(plus(was[k], plus(v, was[k], -1), x)) if isinstance(v, tuple) else was[k] + (v - was[k]) * x
            path[t] = segments(pose, len(links))
        cell = op['cell']; c = [p + .5 for p in cell]
        out.append((t0, -1, {'do': 'set', 'cells': [[*cell, *cell]], 'state': 'create:rope'}))
        for i, l in enumerate(links):
            out.append((t0, -.9, {'do': 'show', 'cells': [[*cell, *cell]], 'side': 'down', 'ticks': 0, 'as': l}))
            out.append((t0, -.8, {'do': 'pivot', 'link': l, 'at': s.enc(Vec(c))}))
            m, r = path[t0][i]
            out.append((t0, -.7, {'do': 'move', 'link': l, 'by': s.enc(Vec(plus(m, c, -1)))}))
            out.append((t0, -.7, {'do': 'turn', 'link': l, 'by': s.enc(Vec(r))}))
            for t in range(t0 + 1, min(end, stop)):
                push(l, 'move', t, plus(path[t][i][0], path[t - 1][i][0], -1))
                push(l, 'turn', t, [(p - q + 180) % 360 - 180 for p, q in zip(path[t][i][1], path[t - 1][i][1])])
            if stop < 1 << 30: out.append((stop, 1, {'do': 'hide', 'link': l, 'side': 'down'}))

    # CustomParrotSectionLockInstruction: попугай едет вместе с секцией
    def lock(s, t0, op, track, push):
        was = [0., 0., 0.]
        for t in range(t0, t0 + op['ticks']):
            o, r, at = track(op['link'], 'move', t), track(op['link'], 'turn', t), op['at']
            pivot = op['pivot']
            now = plus(plus(turned(plus(at, pivot, -1), r), pivot), o); now = plus(now, at, -1)
            push(op['parrot'], 'move', t, plus(now, was, -1)); was = now


def turned(v, deg):
    x, y, z = v
    for i in (2, 1, 0):
        c, k = math.cos(math.radians(deg[i])), math.sin(math.radians(deg[i]))
        if i == 2: x, y = x * c - y * k, x * k + y * c
        elif i == 1: x, z = x * c + z * k, z * c - x * k
        else: y, z = y * c - z * k, y * k + z * c
    return [x, y, z]


def segments(p, n):
    """RopeStrandElement.renderLast: провисшая верёвка; отсюда — середина и наклон каждого из `n` звеньев."""
    pts = []
    for i in range(n + 1):
        t = i / n
        v = plus(p['start'], plus(p['end'], p['start'], -1), t)
        v[1] = max(v[1] - max(0, min(1, 1 - (t - .5) ** 2 * 4)) * p['sog'], p['floor']); pts.append(v)
    out = []
    for a, b in zip(pts, pts[1:]):
        d = plus(b, a, -1); l = math.sqrt(sum(c * c for c in d)) or 1; d = [c / l for c in d]
        if d[1] < 0: d = [-c for c in d]
        out.append(([(q + r) / 2 for q, r in zip(a, b)], [math.degrees(math.atan2(d[2], d[1])), 0., math.degrees(-math.asin(max(-1, min(1, d[0]))))]))
    return out


def slowdown(angle, v, most, k):
    """BearingSlowdownController для винта с четвертной симметрией: угол через `k` тиков и доехал ли он."""
    f = 2.5; most = min(most, 30)
    far = most * v
    to = 90 * math.floor((angle + far / f) / 90 + .5)
    off = angle - to; scaled = off * f + far
    a, b = (1 + f) * off + far, (1 + f) * (f * off + far)
    top = abs(v)
    if abs(b) > .001 and 0 < (a + far) / b < 1:
        x = (f - 1) * a / b
        if x > 0: top = max(top, abs(a * x ** (f - 1) / most))
    n = max(most * top / (120 / most), 2) if top < 120 / most else most
    x = k / n
    return (to, True) if x >= 1 else (to + (off + x * scaled) * (1 - x) ** f, False)


def chunks(d, cuts, eps):
    """Приращения по тикам → наименьшее число равномерных движений: (тик, сдвиг, сколько тиков).
    Ошибка внутри куска не больше `eps`, в концах кусков её нет."""
    ts = sorted(t for t, v in d.items() if any(abs(c) > 1e-9 for c in v))
    i = 0
    while i < len(ts):
        t0, total, path = ts[i], list(d[ts[i]]), [list(d[ts[i]])]
        j = i + 1
        while j < len(ts) and ts[j] == ts[j - 1] + 1 and ts[j] not in cuts:
            new = plus(total, d[ts[j]]); n = len(path) + 1
            if any(abs(p[c] - new[c] * (k + 1) / n) > eps for k, p in enumerate(path) for c in range(3)): break
            total = new; path.append(new); j += 1
        yield t0, total, len(path)
        i = j


# ------------------------------------------------------------------ значения Java, которых нет у сцен Create
SKIPPED = {
    'PullTheAssemblerKronkInstruction': 'рычаг сборщика', 'NavTableRotationInstruction': 'стрелка навигационного стола',
    'AltitudeSensorVisualHeightInstruction.Linear': 'стрелка высотомера', 'AltitudeSensorVisualHeightInstruction.Radial': 'стрелка высотомера',
    'GimbalSensorVisualRotationInstruction': 'карданный датчик', 'LinkDockingConnectorsInstruction': 'ножки разъёма',
    'ToggleConnectorLockInstruction': 'защёлка разъёма', 'SetPropellerSailsInstruction': None, 'CustomToggleBaseShadowInstruction': 'тень основания',
    'CustomGyroBearingTiltInstruction': 'наклон гироскопа', 'TranslateYSceneInstruction': 'высота камеры', 'ScaleSceneInstruction': 'масштаб камеры',
}
#: AirPressureScenes.PressureItem и наследники: id, имя, сила, куда указывать, датчик, сдвиг, зависает ли.
PRESSURE = {
    'PropellerBearing': ('propeller_pressure', 'Effect of Air Pressure on Propeller Bearings', 'Propeller Bearings', 'Thrust', (4.5, 2.5, 4.5), (3, 1, 3), 0, False),
    'GyroBearing': ('gyro_pressure', 'Effect of Air Pressure on Gyroscopic Propeller Bearings', 'Gyroscopic Propeller Bearings', 'Thrust', (4.5, 2.5, 4.5), (3, 1, 3), 0, True),
    'Miniprop': ('miniprop_pressure', 'Effect of Air Pressure on Propellers', 'Propellers', 'Thrust', (3.5, 2.5, 5.5), (3, 1, 3), 0, False),
    'Burner': ('burner_pressure', 'Effect of Air Pressure on Hot Air Burners', 'Hot Air Burners', 'Lift', (4.5, 1.5, 4.5), (4, 1, 3), -1, True),
    'Vent': ('vent_pressure', 'Effect of Air Pressure on Steam Vents', 'Steam Vents', 'Lift', (4.5, 1.5, 4.5), (4, 1, 3), -1, True),
}
CONSTANTS = {}


# цвета сил — те же, что на нашей схеме конструкции (src/forces.rs)
FORCES = {'PROPULSION': 0xc15a3a, 'LIFT': 0x2f7fb5, 'GRAVITY': 0x7a5c99}
OWN = {f.stem for f in UP.rglob('*BlockEntity.java')}


class AeroScenes(Aero):
    # ---------------------------------------------------------- имена
    def item(s, v):
        if isinstance(v, Static):
            c, _, f = v.path.rpartition('.')
            ns = {'SimBlocks': 'simulated', 'SimItems': 'simulated', 'AeroBlocks': 'aeronautics', 'AeroItems': 'aeronautics', 'OffroadBlocks': 'offroad'}.get(c)
            if ns: return owned(ns, CONST.get(f, f.lower()))
        return super().item(v)

    def warn_prop(s, st): return s.convert(st.id, st.props) if st.id.startswith(MOD) else st

    def enc(s, v):
        if isinstance(v, State): v = s.warn_prop(v)
        return super().enc(v)

    def new(s, t, a):
        k = t.replace('<>', '')
        if k in SKIPPED: return Obj(kind='skip', what=SKIPPED[k])
        if k == 'SceneScheduler': return Obj(kind='scheduler', seqs=[])
        if k == 'ArrayList': return list(a[0]) if a else []
        if k == 'ElementLinkImpl': return s.link()
        if k == 'CompoundTag': return Obj(kind='tag')
        if k == 'BoundingBox': return Obj(kind='bounds', lo=tuple(a[:3]), hi=tuple(a[3:]))
        if k == 'Color': return Obj(kind='color', rgb='%02x%02x%02x' % tuple(int(c) for c in a))
        if k == 'DustParticleOptions': return {'type': 'minecraft:dust', 'color': a[0]['rgb'] if isinstance(a[0], Obj) else a[0], 'scale': s.enc(a[1])}
        if k == 'BlockParticleOption': return {'type': 'minecraft:block', 'state': s.warn_prop(a[1]).json()}
        if k == 'AirParticleData': return {'type': 'create:air'}
        if k in ('Vector3d', 'Vector3f'): return Vec(map(float, a or (0, 0, 0)))
        if k == 'Matrix3d': return Obj(kind='matrix', m=[float(x) for x in a] or [1., 0, 0, 0, 1., 0, 0, 0, 1.])
        if k == 'Random': return Obj(kind='random')
        if k == 'PonderLineRecord': return (list(a[0]), list(a[1]))
        if k == 'ScrollingSceneRecord': return Obj(kind='scroll', close=a[1], far=a[2], by=Vec(c * a[4] for c in a[3].v), ticks=a[5])
        if k == 'ChainConveyorParrotElement' or k.endswith('.ChainConveyorParrotElement'): return super().new('ChainConveyorParrotElement', a)
        if k in ('GlobalPos', 'LodestoneTracker'): return None
        if k == 'KeybindWindowElement': return Obj(kind='keys', at=a[0], side=a[1])
        if k == 'CreateParrotInstruction': return Obj(kind='do', run=lambda o: a[2].update(link=s.x_createBirb(a[2]['at'], a[2]['pose'])))
        if k == 'TextWindowElement': return Obj(kind='window')
        if k == 'ShowInputInstruction': return Obj(kind='do', run=lambda o: a[0].update(op=s.x_showControls(a[0]['at'], a[0]['side'], a[1])[1]))
        if k == 'TextInstruction': return Obj(kind='do', run=lambda o: a[0].update(op=s.x_showText(a[1])[1]))
        if k == 'RopeStrandElement': return s.rope_element(*a)
        if k == 'AABB' and len(a) == 1 and isinstance(a[0], Obj): return Obj(lo=Vec(map(float, a[0]['lo'])), hi=Vec(c + 1. for c in a[0]['hi']))
        f = getattr(s, 'n_' + k.replace('.', '_'), None)
        if f: return Obj(kind='do', run=f(*a))
        return super().new(t, a)

    # ---------------------------------------------------------- инструкции оригинала
    def n_ChaseAABBWithLinkInstruction(s, link, c, slot, bb, n, shift):
        return lambda o: s.raw('chase', link=link.name if link else None, color=s.colour(c), slot=s.slot(slot), box=box3(bb), ticks=n)
    def n_AirflowAABBInstruction(s, c, bb, n, d, speed, gap, ein=True, eout=False):
        return lambda o: s.raw('air', color=s.colour(c), box=box3(bb), ticks=n, dir=d, speed=speed, spacing=gap, **{'in': ein, 'out': eout})
    def n_RotateSceneInstruction(s, x, y, rel): return lambda o: s.camera(x, y)
    def camera(s, x, y):
        if y: s.x_rotateCameraY(y)
        if x: s.skip('наклон камеры')
    def n_DisplayWorldSectionInstruction(s, n, d, sel, into):
        into = s.apply(into, []) if into is not None else None
        return lambda o: s.emit('show', cells=sel, side=d, into=into, ticks=n if n != 15 else None)
    def n_FadeOutOfSceneInstruction(s, n, d, l):
        return lambda o: s.emit('hide', link=l, side=d) if n else s.emit('remove', link=l)
    def n_RedstoneSignalInstruction(s, sel, signal): return lambda o: s.redstone(sel, signal)
    def redstone(s, sel, n):
        sets = collections.defaultdict(set)
        for p in sel.all():
            b = s.blocks.get(tuple(p))
            if not b: continue
            name, pr = b['Name'], b.get('Properties', {})
            if 'nixie_tube' in name: s.emit('data', cells=s.sel1(p), set={'RedstoneStrength': n}); continue
            if name == 'create:analog_lever': s.emit('data', cells=s.sel1(p), set={'State': n})
            have = {}
            if 'power' in pr: have['power'] = str(n)
            if 'powered' in pr: have = {'powered': str(n > 0).lower()}
            if 'lit' in pr and 'powered' not in pr: have['lit'] = str(n > 0).lower()
            if have: sets[json.dumps(have, sort_keys=True)].add(tuple(p))
        for st, cells in sorted(sets.items()): s.emit('change', cells=Sel(cells), set=json.loads(st))
    def n_TickingStoppingInstruction(s, i): return lambda o: s.halt(i)
    def halt(s, i): s.raw('halt', obj=i)
    def n_PropellerRotateInstruction(s, pos, l, d, rpm, sails):
        return lambda o: s.raw('prop', obj=o, pos=pos, link=l.name if l else None, dir=d, rpm=float(rpm), sails=float(sails))
    def n_ChangePropellerRotateInstruction_AddSection(s, i, l): return lambda o: s.raw('change', obj=i, what='add', link=l.name)
    def n_ChangePropellerRotateInstruction_SetRotationRate(s, i, r): return lambda o: s.raw('change', obj=i, what='rate', rpm=float(r))
    def n_ChangePropellerRotateInstruction_StopRotation(s, i, n): return lambda o: s.raw('change', obj=i, what='stop', ticks=int(n))
    def n_ChangePropellerRotateInstruction_StopParticles(s, i): return lambda o: s.raw('change', obj=i, what='quiet')
    def n_ChangePropellerRotateInstruction_SetParticles(s, i, *a):
        at = None
        if len(a) == 6: at, *a = a
        l, amount, speed, r, _ = a
        return lambda o: s.raw('change', obj=i, what='particles', link=l.name if l else None, at=at, amount=float(amount), speed=float(speed), radius=float(r))
    def n_PropellerParticleSpawningInstruction(s, l, pos, d, n, amount, speed, r, hit=False):
        return lambda o: s.raw('blow', obj=o, link=l.name if l else None, pos=pos, dir=d, ticks=n, amount=float(amount), speed=float(speed), radius=float(r))
    def n_ScrollingSceneInstruction(s, r, close): return lambda o: s.scroll(r, close)
    def scroll(s, r, close):
        s.ease(r['close'] if close else r['far'], 'move', Vec(-2 * c for c in r['by']), 0, EASE['linear'])
        for l in (r['close'], r['far']): s.ease(l, 'move', r['by'], r['ticks'], EASE['linear'])
    def ease(s, l, kind, by, n, f): s.raw('ease', link=l.name, kind=kind, by=tuple(by), ticks=int(n), fn=f)
    def n_OffsetBreakParticlesInstruction(s, bb, st):
        lo, hi = box3(bb)
        whole = all(abs(p - round(p)) < 1e-6 and q - p > .99 for p, q in zip(lo, hi))
        kind = {'type': 'minecraft:block', 'state': s.warn_prop(st).json()}
        at = Vec((p + min(q, p + 1)) / 2 for p, q in zip(lo, hi))
        return lambda o: s.emit('particles', at=at, kind=kind, jitter=.35, spread=whole or None, n=32 if whole else 8)
    def n_ChasingLineInstruction(s, *a):
        if isinstance(a[0], tuple) and len(a[0]) == 2 and isinstance(a[0][0], list):
            if isinstance(a[1], tuple): one, two, size, c, slot, n, hold, f = a
            else: two, size, c, slot, n, hold, f = a; one = (two[0], two[0])
        else:
            p, q, size, c, *rest = a
            n, hold, f = rest[-3:]; one, two = (list(p), list(p)), (list(p), list(q))
        return lambda o: s.raw('grow', **{'from': one}, to=two, lerp=int(n), hold=int(hold), fn=f, color=s.hexed(c), big=size >= 2)
    def hexed(s, c):
        if isinstance(c, Static): return c.path.replace('.getColor', '').rpartition('.')[2].lower()
        return f'{c:06x}' if isinstance(c, int) else c
    def n_ColoredValueSlotInstruction(s, scene, at, side, rot, c, n):
        lo = [p - q * 3 / 128 - (0 if q else 11 / 128) for p, q in zip(at, side.v)]
        hi = [p - q * 3 / 128 + (0 if q else 11 / 128) for p, q in zip(at, side.v)]
        return s.n_OBBOutlineInstruction(Obj(lo=lo, hi=hi), rot, False, c, None, n)
    def n_OBBOutlineInstruction(s, bb, rot, big, c, slot, n):
        lo, hi = box3(bb); mid = [(p + q) / 2 for p, q in zip(lo, hi)]
        (sa, ca), (sb, cb), (sy, cy) = [(math.sin(math.radians(x)), math.cos(math.radians(x))) for x in rot]
        m = [cb * cy, sa * sb * cy - ca * sy, ca * sb * cy + sa * sy, cb * sy, sa * sb * sy + ca * cy, ca * sb * sy - sa * cy, -sb, sa * cb, ca * cb]
        pt = lambda i, j, k: plus([sum(m[3 * q + r] * v[q] for q in range(3)) for r in range(3)], mid) if [v := [(lo, hi)[e][w] - mid[w] for w, e in enumerate((i, j, k))]] else None
        edges = []
        for i, j, k in ((0, 1, 1), (1, 0, 1), (1, 1, 0)):
            for a in range(2):
                for b in range(2):
                    free = [i, j, k].index(0); p = [a, b]; p.insert(free, 0); q = list(p); q[free] = 1
                    e = (pt(*p), pt(*q))
                    if sum((x - y) ** 2 for x, y in zip(*e)) > 1e-6: edges.append(e)
        if any(p == q for p, q in zip(lo, hi)): edges = [e for i, e in enumerate(edges) if all(sum(abs(x - y) for x, y in zip(e[0], o[0])) + sum(abs(x - y) for x, y in zip(e[1], o[1])) > 1e-4 for o in edges[:i])]
        return lambda o: s.raw('obb', edges=edges, color=s.colour(c), ticks=n, big=big)
    def n_WindstreamInstruction(s, bb, d, size, c, slot, n, hold):
        lo, hi = box3(bb); at = [p + (q - p) * s.random() for p, q in zip(lo, hi)]
        return lambda o: s.raw('wind', at=at, dir=list(d), color=s.colour(c), lerp=n, hold=hold)
    def random(s):
        s.rand = (s.rand * 1103515245 + 12345) % 2 ** 31
        return (s.rand >> 8) / 2 ** 23
    def n_ChangeBoreheadAndContraptionSpeedInstruction(s, pos, l, axis, rpm):
        return lambda o: s.raw('bore', obj=o, link=l.name, axis=(axis.path if isinstance(axis, Static) else str(axis)).rpartition('.')[2][-1], rpm=float(rpm))
    def n_StopBoreheadBearingAndContraptionInstruction(s, pos, i, forced): return lambda o: s.raw('borestop', obj=i, forced=forced)
    def n_CustomParrotSectionLockInstruction(s, l, parrot, at, n):
        pivot = [0., 0., 0.]
        return lambda o: s.raw('lock', link=l.name, parrot=parrot.name, at=list(at), ticks=n, pivot=pivot)
    def n_CustomParrotFlappingInstruction(s, l, *a): return lambda o: s.emit('pose', link=l, pose='flap' if a else 'poi')
    def n_CreateRopeStrandInstruction(s, r): return lambda o: s.raw('rope', obj=r, pose=r['pose'], links=r['links'], cell=r['cell'])
    def n_RemoveRopeStrandInstruction(s, r, scene): return lambda o: s.raw('ropeend', obj=r)
    def rope_element(s, a, b, length, sog, floor=-1e9):
        most = math.ceil(math.dist(a, b) + .3)
        if s.free is None:
            X, Y, Z = s.size
            s.free = next((x, y, z) for y in range(Y - 1, -1, -1) for x in range(X - 1, -1, -1) for z in range(Z - 1, -1, -1)
                          if s.blocks.get((x, y, z), {}).get('Name', 'minecraft:air') == 'minecraft:air')
        return Obj(kind='rope', pose=dict(start=Vec(a), end=Vec(b), length=float(length), sog=float(sog), floor=float(floor)),
                   links=[s.link().name for _ in range(most)], cell=s.free, next={})

    # ---------------------------------------------------------- вызовы
    def x_addInstruction(s, f):
        if isinstance(f, Obj):
            k = f.get('kind')
            if k == 'skip':
                if f['what']: s.skip(f['what'])
                return
            if k == 'do': f['run'](f); return
        if f is None: raise Unknown('пустая инструкция')
        if isinstance(f, Lambda) and len(f.params) == 1:
            log = []
            try: s.apply(f, [Rec(log, 'w')])
            except Unknown: log = []
            if log and log[0][0] == 'w.linkElement': log[0][1][1].name = log[0][1][0]['link'].name; return
        super().x_addInstruction(f)
    x_enqueueCallback = x_addInstruction

    def call(s, r, m, a):
        v = s.on_mine(r, m, a)
        return super().call(r, m, a) if v is NotImplemented else v

    def on_scene(s, r, m, a):
        seq = None
        if isinstance(r, Rec) and r.path.startswith('scene'): seq = getattr(r, 'seq', s.main)
        elif isinstance(r, tuple) and len(r) == 2 and r[0] in ('text', 'input'): seq = s.owner[id(r[1])]
        if seq is None: return NotImplemented
        s.cur = seq
        if isinstance(r, Rec):
            if r.path == 'scene' and m == 'sync': return seq.sync(a[0])
            if r.path == 'scene' and m == 'getDuration': return seq.time
            if r.path == 'scene.getScene':
                if m == 'getOutliner': return None
                if m == 'resolve': return a[0]
                if m == 'builder': v = Rec([], 'scene'); v.seq = seq; return v
        v = super().on_scene(r, m, a)
        if isinstance(v, Rec): v.seq = seq
        return v

    def on_text(s, r, m, a):
        op = r[1]
        if m == 'text':
            s.text += 1; op['text'] = f'text_{s.text}'
            want = s.langs[s.ns].get(f'{s.ns}.ponder.{s.title}.text_{s.text}')
            if want is None: raise Unknown(f'no text {s.title}.text_{s.text}')
            if isinstance(a[0], str) and re.sub(r'\W', '', want) != re.sub(r'\W', '', a[0]): s.warn(f'text_{s.text}: {want!r} вместо {a[0]!r}')
            if len(a) > 1: op['args'] = [s.text_arg(x) for x in a[1:]]
            return r
        if m == 'sharedText':
            k = a[0].path.rpartition('.')[2] if isinstance(a[0], Static) else a[0]
            if f'{s.ns}.ponder.shared.{k}' not in s.langs[s.ns]: raise Unknown('shared text ' + str(k))
            op['shared'] = k; return r
        return super().on_text(r, m, a)

    def on_input(s, r, m, a):
        if m == 'keybind': s.skip('клавиша Alt в подсказке'); return r
        return super().on_input(r, m, a)

    def x_title(s, id, t):
        s.title = id
        want = s.langs[s.ns].get(f'{s.ns}.ponder.{id}.header')
        if want is None: raise Unknown('no title ' + id)
        if want != t: s.warn(f'header {want!r} вместо {t!r}')

    def x_modifyBlockEntityNBT(s, sel, cls, f, redraw=False):
        mine = {p for p in sel.all() if s.ours_at(p)}
        if cls.path.split('.')[0] in OWN: s.skip('данные блока ' + cls.path.replace('BlockEntity.class', '')); return
        if mine: s.skip('данные блока ' + cls.path.replace('BlockEntity.class', ''))
        rest = sel.all() - mine
        if not rest: return
        log = []
        try: s.apply(f, [Rec(log, 'nbt')])
        except Unknown as x:
            if cls.path.split('.')[0] in OWN: s.skip('данные блока ' + cls.path.replace('BlockEntity.class', '')); return
            raise
        if any('getCompound' in path for path, _ in log): s.skip('вложенные данные блока'); return
        super().x_modifyBlockEntityNBT(Sel(rest) if mine else sel, cls, f, redraw)

    def x_modifyBlockEntity(s, p, cls, f):
        if isinstance(f, Static) and f.path.endswith('::markVirtual'): return
        if s.ours_at(p) or cls.path.split('.')[0] in OWN: s.skip('данные блока ' + cls.path.replace('BlockEntity.class', '')); return
        super().x_modifyBlockEntity(p, cls, f)

    def machine(s, p, log):
        if log and log[0][0] == 'be.updateRedstoneStrength':
            s.emit('data', cells=Sel({tuple(p)}), set={'RedstoneStrength': log[0][1][0]}); return
        super().machine(p, log)

    def range(s, a, b=None): return int(s.random() * a) if b is None else a + int(s.random() * (b - a))

    def on_mine(s, r, m, a):
        if isinstance(r, Stack) and m == 'setCount': r.count = a[0]; return None
        if isinstance(r, tuple) and m == 'toString': return json.dumps(r)
        if isinstance(r, Static):
            c, _, tail = r.path.rpartition('.')
            if r.path == 'SimConfigService.INSTANCE': return True if m == 'clientLoaded' else r
            if r.path == 'SimConfigService.INSTANCE.itemConfig.displayProperties': return Static('BlockPropertiesTooltip.Condition.GOGGLES')
            if m == 'asItem' and c in ('Blocks', 'SimBlocks', 'AeroBlocks', 'AllBlocks'): return r
            if c == 'ForceGroups' and m == 'get': return FORCES[tail]
            if m == 'getDefaultInstance' and c == 'Blocks': return Stack(s.item(r))
            if r.path == 'AeroFluid':
                return r if m == 'defaultFluidState' else State(f'{MOD}:levitite_blend') if m == 'createLegacyBlock' else NotImplemented
            if r.path == 'ExpandedParrotElement' and m == 'create': return Obj(kind='parrot', at=a[0], pose=a[1])
            if r.path == 'Optional' and m == 'of': return a[0]
            if r.path == 'DataComponentPatch' and m == 'builder': return Obj(kind='patch')
            if r.path == 'SmoothMovementUtils':
                if m == 'asymptoticAcceleration': return asymptotic(a[0])
                return EASE[m]
            if r.path in ('CustomAnimateWorldSectionInstruction', 'CustomAnimateParrotInstruction'):
                l, by, n, f = a
                return Obj(kind='do', run=lambda o: s.ease(l, 'move' if m == 'move' else 'turn', by, n, f))
            if r.path in ('AnimateWorldSectionInstruction', 'AnimateParrotInstruction'):
                return Obj(kind='do', run=lambda o: s.ease(a[0], 'move' if m == 'move' else 'turn', a[1], a[2], EASE['linear']))
            if r.path == 'CustomMoveBaseShadowInstruction': return Obj(kind='skip', what='тень основания')
            if r.path == 'SimAnimateBEInstruction': return Obj(kind='skip', what={'steeringWheel': 'угол штурвала', 'torsionSpring': 'угол торсиона'}[m])
            if r.path == 'Math':
                if m in ('sin', 'cos', 'exp'): return getattr(math, m)(a[0])
                if m == 'toRadians': return math.radians(a[0])
                if m == 'floor': return float(math.floor(a[0]))
                if m in ('max', 'min', 'abs'): return {'max': max, 'min': min, 'abs': abs}[m](*a)
                if m == 'clamp': return max(a[1], min(a[2], a[0]))
            if r.path == 'Mth' and m in ('floor', 'ceil'): return getattr(math, m)(a[0])
            if r.path == 'JOMLConversion': return Vec(a[0])
            if r.path == 'AABB' and m == 'unitCubeFromLowerCorner': return Obj(lo=Vec(a[0]), hi=Vec(c + 1 for c in a[0]))
            if r.path == 'AABB' and m == 'ofSize': return Obj(lo=Vec(c - d / 2 for c, d in zip(a[0], a[1:])), hi=Vec(c + d / 2 for c, d in zip(a[0], a[1:])))
            if r.path == 'Direction' and m == 'fromYRot': return Dir(['SOUTH', 'WEST', 'NORTH', 'EAST'][math.floor(a[0] / 90 + .5) & 3])
            if r.path == 'Direction' and m == 'from2DDataValue': return Dir(['SOUTH', 'WEST', 'NORTH', 'EAST'][a[0] % 4])
            if r.path == 'Vec3' and m == 'atBottomCenterOf': return Vec((a[0][0] + .5, float(a[0][1]), a[0][2] + .5))
            if r.path == 'String' and m == 'valueOf': return str(a[0])
            if r.path == 'Objects' and m == 'requireNonNull': return a[0]
            if r.path == 'Create.RANDOM': return s.random() if m in ('nextFloat', 'nextDouble') else s.range(*a)
            if m in ('getDefaultState', 'defaultBlockState') and c in ('SimBlocks', 'AeroBlocks', 'OffroadBlocks'): return State(s.item(r))
            if m in ('asStack', 'getDefaultInstance') and c in ('SimBlocks', 'SimItems', 'AeroBlocks'): return Stack(s.item(r))
            if m == 'get' and tail in ('DYED_ENVELOPE_BLOCKS', 'ENVELOPE_ENCASED_SHAFTS', 'DYED_SYMMETRIC_SAILS'):
                dye = a[0].path.rpartition('.')[2].lower()
                return Static(c + '.' + {'DYED_ENVELOPE_BLOCKS': '%s_envelope', 'ENVELOPE_ENCASED_SHAFTS': '%s_envelope_encased_shaft', 'DYED_SYMMETRIC_SAILS': '%s_symmetric_sail'}[tail].replace('%s', dye).upper())
            if r.path == 'PonderPalette' or c == 'PonderPalette':
                if m == 'getColor': return Static(r.path + '.getColor')
            if r.path == 'AeroLevititeService.INSTANCE': return {'getFluid': Static('AeroFluid'), 'getBucket': Static('AeroItems.LEVITITE_BLEND_BUCKET')}.get(m, NotImplemented)
        if isinstance(r, Obj):
            k = r.get('kind')
            if k == 'patch': return r
            if k == 'keys' and m == 'builder': return ('input', r['op'])
            if k == 'window': return ('text', r['op']) if m == 'builder' else None
            if k == 'matrix' and m in ('rotateX', 'rotateY', 'rotateZ'):          # JOML: M·R, столбцы подряд
                c, q, i = math.cos(a[0]), math.sin(a[0]), 'XYZ'.index(m[-1]); u, w = (i + 1) % 3, (i + 2) % 3
                v = list(r['m']); p, z = v[3 * u:3 * u + 3], v[3 * w:3 * w + 3]
                v[3 * u:3 * u + 3] = [e * c + f * q for e, f in zip(p, z)]; v[3 * w:3 * w + 3] = [f * c - e * q for e, f in zip(p, z)]
                return Obj(kind='matrix', m=v)
            if k == 'bounds' and m == 'getCenter': return Pos(p + (q - p + 1) // 2 for p, q in zip(r['lo'], r['hi']))
            if k == 'scheduler':
                if m == 'get':
                    while len(r['seqs']) <= a[0]: r['seqs'].append(Seq())
                    v = Rec([], 'scene'); v.seq = r['seqs'][a[0]]; return v
                if m == 'run': s.schedule(r['seqs']); return None
            if k == 'random': return s.random() if m in ('nextFloat', 'nextDouble') else s.range(*a)
            if k == 'rope' and m == 'modify': return Obj(kind='ropemove', rope=r, ticks=a[0], fn=EASE['linear'], to={})
            if k == 'ropemove':
                if m == 'setInterpolator': r['fn'] = a[0]; return r
                if m == 'start': s.cur = getattr(a[0], 'seq', s.main); s.raw('ropemove', obj=r['rope'], ticks=r['ticks'], fn=r['fn'], to=r['to']); return r
                if m.startswith('set'): r['to'][m[3:].lower()] = Vec(a[0]) if isinstance(a[0], tuple) else float(a[0]); return r
            if k == 'pressure': return s.pressure(r, m, a)
            if k == 'color': return r
            if k == 'bounds' and m in ('minX', 'minY', 'minZ', 'maxX', 'maxY', 'maxZ'): return r['lo' if m[:3] == 'min' else 'hi']['XYZ'.index(m[3])]
            if k == 'matrix' and m == 'transform':
                v = a[0]; return Vec(sum(r['m'][3 * q + i] * v[q] for q in range(3)) for i in range(3))
            if 'lo' in r and m in ('getXsize', 'getYsize', 'getZsize'): i = 'XYZ'.index(m[3]); return r['hi'][i] - r['lo'][i]
        if isinstance(r, Dir):
            if m == 'getCounterClockWise': return r.opposite().opposite() if False else Dir({'NORTH': 'WEST', 'WEST': 'SOUTH', 'SOUTH': 'EAST', 'EAST': 'NORTH'}[r.name])
            if m == 'getUnitVec3i': return Pos(r.v)
        if isinstance(r, int) and m == 'color': return r
        if isinstance(r, Stack) and m == 'applyComponents': return None
        if isinstance(r, list) and m == 'remove': return r.remove(a[0]) if a[0] in r else r.pop(a[0])
        if isinstance(r, Pos):
            if m == 'getBottomCenter': return Vec((r[0] + .5, float(r[1]), r[2] + .5))
            if m == 'getCenter': return Vec(c + .5 for c in r)
            if m == 'multiply': return Pos(c * a[0] for c in r)
            if m == 'cross': x, y = r, a[0]; return Pos((x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]))
        if isinstance(r, Vec):
            if m in ('sub', 'add', 'subtract') and len(a) in (1, 3):
                k = 1 if m == 'add' else -1; d = a[0] if len(a) == 1 else a
                return Vec(plus(r, d, k))
            if m == 'mul' or m == 'multiply': d = a if len(a) == 3 else a[0] if isinstance(a[0], tuple) else [a[0]] * 3; return Vec(p * q for p, q in zip(r, d))
            if m == 'normalize': l = math.sqrt(sum(c * c for c in r)) or 1; return Vec(c / l for c in r)
            if m == 'length': return math.sqrt(sum(c * c for c in r))
        if callable(r) and m in ('apply', 'get'): return r(*a)
        if isinstance(r, list) and m == 'addAll': r += a[0]; return True
        if isinstance(r, list) and m == 'clear': r.clear(); return None
        if isinstance(r, State) and m == 'is': return r.id == s.item(a[0])
        return NotImplemented

    def field(s, r, m):
        if isinstance(r, Static) and r.path == 'Math' and m == 'PI': return math.pi
        if isinstance(r, Obj):
            if m in ('minX', 'minY', 'minZ', 'maxX', 'maxY', 'maxZ') and 'lo' in r: return r['lo' if m[:3] == 'min' else 'hi']['XYZ'.index(m[3])]
        return super().field(r, m)

    def step(s, k, n, e):
        if k == 'TRY' and 'breakBlocksOnCrystallize' in n.get('opaque', ''): e.find('pass').v['pass'] = True; return
        super().step(k, n, e)

    def math(s, k, a, b):
        if k in ('LEFT_SHIFT', 'RIGHT_SHIFT', 'AND', 'OR', 'XOR'):
            return {'LEFT_SHIFT': lambda: a << b, 'RIGHT_SHIFT': lambda: a >> b, 'AND': lambda: a & b, 'OR': lambda: a | b, 'XOR': lambda: a ^ b}[k]()
        return super().math(k, a, b)

    def x_modifyBlocks(s, sel, f, dust):
        if 'is' not in str(f.body) or '"is"' not in json.dumps(f.body): return super().x_modifyBlocks(sel, f, dust)
        by = collections.defaultdict(set)                       # правка зависит от блока: считаем по клеткам шаблона
        for p in sel.all():
            b = s.blocks.get(tuple(p))
            if not b: continue
            was = s.convert(ours(b['Name']), b.get('Properties', {})); now = s.apply(f, [was])
            if now is not was: by[now.json()].add(tuple(p))
        for st, c in sorted(by.items()): s.emit('change', cells=Sel(c), state=st, dust=dust or None)

    def ev(s, n, e):
        if n['kind'] == 'BITWISE_COMPLEMENT': return ~s.ev(n['expr'], e)
        if n['kind'] == 'SWITCH_EXPRESSION':
            v = e.find('configValue').v['configValue'].path.rpartition('.')[2]
            return re.search(r'case ' + v + r' -> yield "(\w+)"', n['opaque'])[1]
        if n['kind'] == 'INSTANCE_OF' or 'instanceof' in str(n.get('opaque', '')):
            name = n['opaque'].split(' instanceof ')[0].strip(' ('); v = e.find(name).v[name]
            e.v['hoverItem'] = v
            return PRESSURE[v['id']][7]
        if n['kind'] in ('POSTFIX_DECREMENT', 'POSTFIX_INCREMENT') and n['expr']['kind'] == 'ARRAY_ACCESS':
            l, i = s.ev(n['expr']['expr'], e), s.ev(n['expr']['index'], e); was = l[i]
            l[i] += 1 if 'INC' in n['kind'] else -1; return was
        v = super().ev(n, e)
        return [0] * len(v) if n['kind'] == 'NEW_ARRAY' and isinstance(v, list) and v and all(x is None for x in v) else v

    # ---------------------------------------------------------- методы, которые проще написать, чем разобрать
    def invoke(s, cls, name, args, this=None):
        if name == 'setNBTValue': s.skip('частота на приёмнике'); return None
        if name == 'modifyKineticSpeed':
            f = s.fn(args[2]); a, b = f(1.), f(2.)
            s.cur = getattr(args[0], 'seq', s.main)
            s.emit('speed', cells=args[1], **({'rpm': a} if a == b else {'times': a})); return None
        if name == 'withinBlockSpace': return Obj(kind='emitter', data=args[0], motion=Vec((0., 0., 0.)), spread=True, wide=args[1])
        if name == 'spawnPotatoCannonProjectile':
            scene, stack, pos, aim, _ = args; s.cur = getattr(scene, 'seq', s.main)
            l = s.link(); s.emit('entity', type='minecraft:item', at=pos, motion=Vec(c * 2.5 for c in aim), item=stack, **{'as': l}); return l
        return super().invoke(cls, name, args, this)

    def fn(s, f): return (lambda x: s.apply(f, [x])) if isinstance(f, Lambda) else f

    # ---------------------------------------------------------- AirPressureScenes: пять подопытных
    def pressure(s, r, m, a):
        id = r['id']; sid, title, name, force, at, sensor, off, _ = PRESSURE[id]
        got = {'getSceneId': sid, 'getSceneTitle': title, 'getItemName': name, 'getForceName': force, 'getPointingPos': Vec(at), 'getSensorPos': Pos(sensor), 'getSceneOffset': off}
        if m in got: return got[m]
        s.cur = s.main
        down = Dir('DOWN')
        def show(*boxes):
            c = set()
            for b in boxes: c |= g.cube(b[:3], b[3:] or b[:3])
            s.emit('show', cells=Sel(c), side=down)
        every = Sel(box=((0, 0, 0), tuple(c - 1 for c in s.size)))
        lever = Sel(box=((3, 1, 4), (4, 1, 4)))
        if id in ('Burner', 'Vent'):
            if m == 'setup':
                show((4, 1, 4)); s.x_idle(5); show((3, 1, 4)); s.x_idle(5)
                for i in range(1, 4): show((3, i, 3), (3, i, 5), (5, i, 5), (5, i, 3)); s.x_idle(2)
                show((2, 4, 2, 6, 7, 6)); s.redstone(lever, 8)
            else: s.redstone(lever, {'increasePower': 12, 'decreasePower': 0}[m])
        elif id == 'Miniprop':
            if m == 'setup':
                show((4, 1, 4)); s.x_idle(5); show((3, 1, 5)); show((5, 1, 3)); s.x_idle(5); show((3, 2, 5)); show((5, 2, 3))
                r['blow'] = [Obj(), Obj()]
                for o, p in zip(r['blow'], ((3, 2, 5), (5, 2, 3))): s.n_PropellerParticleSpawningInstruction(None, Pos(p), down, 1000, 1., 4, 1)(o)
            else:
                s.x_multiplyKineticSpeed(every, 0)
                for o in r['blow']: s.halt(o)
        elif m == 'setup':
            show((4, 1, 4), (5, 1, 5)); s.x_idle(5); show((5, 1, 4, 5, 2, 4)); show((3, 1, 4, 3, 2, 4)); s.x_idle(5); show((4, 2, 4)); s.x_idle(5)
            l = s.x_showIndependentSection(Sel(box=((2, 3, 2), (6, 3, 6))), down)
            r['spin'] = o = Obj()
            s.n_PropellerRotateInstruction(Pos((4, 2, 4)), l, Dir('UP'), 32, 8)(o)
            s.n_ChangePropellerRotateInstruction_SetParticles(o, None, 2., -6., 2., False)(None)
        elif m == 'increasePower':
            s.x_multiplyKineticSpeed(every, 1.5); s.n_ChangePropellerRotateInstruction_SetRotationRate(r['spin'], 48)(None)
        elif m == 'decreasePower':
            s.x_multiplyKineticSpeed(every, 0); s.n_ChangePropellerRotateInstruction_StopRotation(r['spin'], 30)(None)
        else: raise Unknown('pressure ' + m)
        return None


# ------------------------------------------------------------------ что к чему прикреплено
def java(name): return re.sub(r'//[^\n]*', '', next(UP.rglob(name)).read_text())


def items(ref, names):
    ref = ref.strip()
    if m := re.search(r'"(slime_ball|levitite_blend_bucket)"', ref): return ['minecraft:slime_ball' if m[1] == 'slime_ball' else f'{MOD}:levitite_blend_bucket']
    if 'AeroLevititeService' in ref: return [f'{MOD}:levitite_blend_bucket']
    c, f = re.match(r'(\w+)\.([A-Z_0-9]+)', ref).groups()
    if c in ('Items', 'Blocks'): return ['minecraft:' + f.lower()]
    if c in ('AllBlocks', 'AllItems'): return ['create:' + names[f]]
    many = {'PORTABLE_ENGINES': '%s_portable_engine', 'DYED_ENVELOPE_BLOCKS': '%s_envelope'}.get(f)
    if many: return [f'{MOD}:' + many % dye for dye in g.DYES]
    f = CONST.get(f, {'BOREHEAD_BEARING_BLOCK': 'borehead_bearing', 'ROCK_CUTTER_BLOCK': 'rockcutting_wheel'}.get(f, f.lower()))
    return [owned({'S': 'simulated', 'A': 'aeronautics', 'O': 'offroad'}[c[0]], f)]


def boards(ns, file, names):
    out = []
    for part in java(file).split('forComponents(')[1:]:
        head, *rest = part.split('.addStoryBoard(')
        head = head[:head.rindex(')')] if rest else ''
        subj = [i for r in re.split(r',\s*(?=[A-Z])', head) for i in items(r, names)]
        for b in rest:
            b = b.split(';')[0]
            template = re.match(r'\s*"([^"]+)"', b)[1]
            if m := re.search(r'(\w+)\.(\w+)\(\s*\w+\s*,\s*util\s*,\s*(.*?)\)', b):
                x = m[3]
                extra = [x == 'true'] if x in ('true', 'false') else [re.search(r'\.(\w+)\(', x)[1]]
                out.append((subj, ns, template, f'{m[1]}::{m[2]}', tuple(extra)))
            else:
                m = re.search(r'(\w+)::(\w+)', b)
                out.append((subj, ns, template, f'{m[1]}::{m[2]}', ()))
    return out


def tags(names):
    ids, out = {}, collections.OrderedDict()
    for ns, f in (('simulated', 'SimPonderTags.java'), ('aeronautics', 'AeroPonderTags.java')):
        t = java(f)
        for k, v in re.findall(r'([A-Z_]+)\s*=\s*\w+\.path\("(\w+)"\)', t): ids[k] = f'{ns}:{v}'
        for m in re.finditer(r'registerTag\((?:\w+\.)?([A-Z_]+)\)(.*?)\.register\(\);', t, re.S):
            out[ids[m[1]]] = {'id': ids[m[1]], 'icon': items(re.search(r'\.item\((.*?)\)\s*\n', m[2])[1], names)[0], 'index': 'addToIndex' in m[2], 'items': []}
        for m in re.finditer(r'addToTag\((?:\w+\.)?([A-Z_]+)\)(.*?);', t, re.S):
            id = ids.get(m[1]) or 'create:' + {'SAILS': 'windmill_sails'}.get(m[1], m[1].lower())
            for x in re.findall(r'\.add\((.*?)\)\s*(?=\.add|$)', m[2].strip(), re.S):
                for i in items(x, names):
                    if known(i) and i not in out.setdefault(id, {'id': id, 'items': []})['items']: out[id]['items'].append(i)
    return list(out.values())


def known(id):
    """Есть ли такой предмет: в списках оригинала встречается и то, что он сам не выпустил."""
    ns, path = id.split(':')
    if ns in ('minecraft', 'create'): return True
    return any((r / 'data' / ns / 'horizon' / k / f'{path}.json').exists() for r in (ROOT, PHYS) for k in ('block', 'item'))


# Жидкости аддонов physblock в сценах не рисует (запрос 23): пока раствор показан водой.
BLEND = 'minecraft:water'


def tidy(scene):
    """Последняя правка под physblock: имена состояний, крошка по клеткам, не больше 512 частиц за тик."""
    steps, burst = [], []

    def settle():
        total = sum(o.get('n', 1) for o in burst)
        for o in burst if total > 480 else ():
            o['n'] = max(1, int(o.get('n', 1) * 480 / total))
        burst.clear()

    for o in scene['steps']:
        if 'state' in o:
            st = o['state'].replace('horizontal_facing=', 'facing=').replace(f'{MOD}:levitite_blend', BLEND)
            if st.startswith('create:white_sail['): st = re.sub(r',?rotation=\d+', '', st)
            o['state'] = st
        if o['do'] == 'wait': settle()
        if o['do'] == 'dust' and isinstance(o['at'][0], list):
            for b in o['at']:
                b = list(b)
                for x, y, z in itertools.product(*(range(b[i], b[i + 3 if len(b) == 6 else i] + 1) for i in range(3))):
                    steps.append({**o, 'at': [x, y, z]}); burst.append({'n': 10})
            continue
        if o['do'] == 'particles': burst.append(o)
        steps.append(o)
    settle()
    scene['steps'] = steps
    return scene


def main():
    ir = json.load(open(sys.argv[3]))
    langs = {ns: json.loads((UP / ns / 'common/src/generated/resources/assets' / ns / 'lang/en_us.json').read_text()) for ns in ('simulated', 'aeronautics', 'offroad')}
    names = create_names()
    c = AeroScenes(ir, names, langs)
    todo = [b for ns, f in (('simulated', 'SimPonderScenes.java'), ('aeronautics', 'AeroPonderScenes.java'), ('offroad', 'OffroadPonderScenes.java')) for b in boards(ns, f, names)]
    done, fails = {}, []
    for subj, ns, template, method, extra in todo:
        key = (ns, template, method, extra)
        if key in done or any(f[0] == key for f in fails): continue
        try: done[key] = c.compile(method, ns, template, [Obj(kind='pressure', id=x) if isinstance(x, str) else x for x in extra])
        except (Unknown, KeyError, TypeError, AttributeError, IndexError, ValueError, NameError) as x:
            at = traceback.extract_tb(x.__traceback__)[-1]
            fails.append((key, f'{type(x).__name__}: {x} ({Path(at.filename).name}:{at.lineno})'))
            if '-v' in sys.argv: raise
    for k, v in fails: print('НЕ СОБРАНО', *k, '\n     ', v)
    for w in c.warnings: print('внимание:', w)
    print('пропущено:', ', '.join(f'{k} ×{n}' for k, n in c.skipped.most_common()))
    print(len(todo), 'регистраций,', len(done), 'сцен,', len(fails), 'не собрано')
    files, ref = {}, {}
    for key, scene in done.items():
        name = scene['id'] + ('_small' if True in key[3] and key[1] == 'propeller_bearing/thrust' else '')
        while f'scenes/{name}.json' in files: name += '_2'
        ref[key] = name; files[f'scenes/{name}.json'] = tidy(scene)
    subjects = collections.OrderedDict()
    for subj, *key in todo:
        if tuple(key) not in ref: continue
        for i in subj: subjects.setdefault(i, []).append(ref[tuple(key)])
    files['index.json'] = {'scenes': subjects, 'tags': tags(names)}
    text = {k: json.dumps(v, ensure_ascii=False, separators=(',', ':')) + '\n' for k, v in files.items()}
    print(len(subjects), 'предметов,', sum(map(len, text.values())) // 1024, 'КБ')
    if '--write' in sys.argv:
        if fails: sys.exit(1)
        for old in OUT.rglob('*.json'):
            if str(old.relative_to(OUT)) not in text: old.unlink()
        for k, v in text.items(): (OUT / k).parent.mkdir(parents=True, exist_ok=True); (OUT / k).write_text(v)


def create_names():
    """Имена полей AllBlocks/AllItems, которыми пользуются сцены: у Create поле — это id заглавными."""
    odd = {'SAIL': 'white_sail', 'ANDESITE_SCAFFOLD': 'andesite_scaffolding', 'NOZZLE': 'nozzle', 'RAW_ZINC': 'raw_zinc', 'IRON_SHEET': 'iron_sheet'}

    class Names(dict):
        def __contains__(s, k): return True
        def __missing__(s, k): return odd.get(k, k.lower())
    return Names()


if __name__ == '__main__': main()
