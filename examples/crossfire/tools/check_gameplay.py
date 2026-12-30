"""Run after cargo build --release -p isotope_editor. Only a temporary copy is edited."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

PROJECT = Path(__file__).resolve().parents[1]
EDITOR = PROJECT.parents[1] / 'target/release/isotope-editor'


# Only in the temporary copy: says where the watched entities come to rest.
PROBE = '''
entity_type("probe", "Logs the offsets of gates and lifts, and activates or locks one")
property("watch", "", "Names")
property("press", "", "Name")
property("press_at", 1, "Seconds")
property("lock", "", "Name")
property("unlock_at", 5, "Seconds")
state("step", 0, "What it did last")
local last, since, rests = {}, {}, {}
function tick(self)
	local step = get(self, "step")
	if step == 0 and time() > get(self, "press_at") then
		set(self, "step", 1)
		if get(self, "press") ~= "" then
			activate(find(get(self, "press")))
		elseif get(self, "lock") ~= "" then
			set(find(get(self, "lock")), "locked", true)
		end
	elseif step == 1 and get(self, "lock") ~= "" and time() > get(self, "unlock_at") then
		set(self, "step", 2)
		set(find(get(self, "lock")), "locked", false)
	end
	for name in string.gmatch(get(self, "watch"), "%S+") do
		local now = offset(find(name))
		if now ~= last[name] then
			last[name], since[name] = now, time()
		elseif now ~= rests[name] and time() > since[name] + 0.2 then
			rests[name] = now
			log(string.format("%s %.3f", name, now.x + now.y + now.z))
		end
	end
end
'''


def overlaps(a, b):
    return (a[0] < b[3] and a[3] > b[0] and a[1] < b[4] and a[4] > b[1]
            and a[2] < b[5] and a[5] > b[2])


def subtract(box, cover):
    """The slabs of box outside cover."""
    if not overlaps(box, cover):
        return [box]
    middle = box.copy()
    pieces = []
    for axis in range(3):
        high = axis + 3
        if middle[axis] < cover[axis]:
            slab = middle.copy()
            slab[high] = cover[axis]
            middle[axis] = cover[axis]
            pieces.append(slab)
        if middle[high] > cover[high]:
            slab = middle.copy()
            slab[axis] = cover[high]
            middle[high] = cover[high]
            pieces.append(slab)
    return pieces


def check_slopes(shapes):
    """Reject slopes whose entire bounds are filled by static boxes."""
    boxes, wedges = [], []
    for line in shapes:
        words = line.split()
        if words[0] == 'cylinder' or {'turn', 'pitch', 'roll', 'entity'}.intersection(words):
            continue
        bounds = list(map(float, words[2:5] + words[6:9]))
        if words[0] == 'box':
            boxes.append(bounds)
        else:
            wedges.append((line, bounds))
    for line, bounds in wedges:
        remaining = [bounds]
        for box in boxes:
            if overlaps(bounds, box):
                remaining = [piece for part in remaining for piece in subtract(part, box)]
                assert remaining, f'Buried slope: {line}'


def landing(state, height):
    return state['on_ground'] and abs(state['position'][2] - height) < .01


CYCLES = [dict(seconds=1), *[dict(seconds=.1, use=True), dict(seconds=3)] * 6]


def check_lifts(play, rests):
    lifts = [  # name, floors, places at the lower and the upper button, and the way from the lower one to the lift
        ('lift-1', 4.064, '5.9 .75 4.064 facing -90', '10.5 .8 8.128 facing -90', 0),
        ('lift-2', 4.47, '18.9 28.4 4.47 facing 0', '15.5 25 8.128 facing -90', -90),
        ('lift-3', 4.064, '-18.8 33.1 4.064 facing 90', '-18.8 33 8.128 facing 90', 180),
        ('lift-4', 4.064, '-9.1 36.5 4.064 facing 180', '-10.4 36.5 8.128 facing 180', -90),
    ]
    for name, floor, below, above, way in lifts:
        down, up = round(floor - 8.128, 3), 0
        probe = f'entity probe  watch {name}'
        for spawn in (below, above):  # Three times up and down with each button.
            play(f'spawn at {spawn}', CYCLES, probe)
            assert rests(name) == [down, up] * 3 + [down], (name, spawn, rests(name))

        walk = dict(seconds=.25, facing=way, forward=1)
        ride = play(f'spawn at {below}', [dict(seconds=1), walk, dict(seconds=8)], probe)
        assert landing(ride['after'][-1], 8.128) and rests(name) == [down, up], (name, ride)

        # It turns around when it comes down on a player, who can walk out.
        under = play(f'spawn at {below}', [
            CYCLES[1], dict(seconds=3), dict(walk, seconds=.15), dict(seconds=6), dict(walk, seconds=.4, facing=way + 180), dict(seconds=.5),
        ], probe + f'  press {name}  press_at 4.5')
        assert under['after'][3]['position'][2] < floor + .01 and landing(under['after'][-1], floor), (name, under)
        assert rests(name) == [down, up], (name, rests(name))


def check_gate(play, rests):
    probe = 'entity probe  watch "bunker-left bunker-right"'
    outside, inside = 'spawn at 3.4 -39.5 2.438 facing -47', 'spawn at 3.4 -43 2.438 facing 0'
    middle = 'spawn at 0 -39.5 2.438 facing -90'
    # Into the way of the leaves, and later out of it.
    pause = [dict(seconds=.3), dict(seconds=.13, forward=1), dict(seconds=5), dict(seconds=.4, forward=1), dict(seconds=5)]
    press_when_locked = [dict(seconds=4), CYCLES[1], dict(seconds=3), CYCLES[1], dict(seconds=3)]
    for spawn, moves, more, closed in [
        (outside, CYCLES, '', [0, 1, 0, 1, 0, 1, 0]),
        (inside, CYCLES, '', [0, 1, 0, 1, 0, 1, 0]),
        (middle, pause, '  press bunker-left', [0]),  # It opens again.
        (middle, pause, '  lock bunker-left  unlock_at 99', [0, 1]),  # It closes once the player is gone.
        (outside, press_when_locked, '  lock bunker-left', [0, 1, 0]),
    ]:
        play(spawn, moves, probe + more)
        for name, open_ in [('bunker-left', -4.08), ('bunker-right', 4.08)]:
            assert rests(name) == [0 if shut else open_ for shut in closed], (spawn, more, rests(name))


def check_fragile(play):
    def end(spawn, *moves):
        return play('spawn at ' + spawn, [dict(seconds=.5), *moves])['after'][-1]['position']

    pane = '16 2.5 8.128 facing -90'
    slowly = [dict(seconds=1, forward=.3), dict(seconds=1, forward=.3, jump=True)]
    assert -1.1 < end(pane, *slowly)[1] < -.5
    assert end(pane, dict(seconds=.3, forward=1), dict(seconds=.7, forward=1, jump=True))[1] < -3
    crate, walk = '-23.6 29 8.128 facing 180', dict(seconds=1, forward=1)
    knock = [dict(seconds=.1, use=True), dict(seconds=.3)]
    assert end(crate, walk)[0] > -24.2 and end(crate, *knock * 2, walk)[0] > -24.2
    assert end(crate, *knock * 3, walk)[0] < -25
    assert end(crate, *knock * 3, dict(seconds=41), walk)[0] > -24.2  # Whole again.


def check(work):
    project = work / 'crossfire'
    shutil.copytree(PROJECT, project)
    path = project / 'maps/start.map'
    lines = path.read_text().splitlines()
    shapes = [line for line in lines if line.startswith(('box ', 'wedge ', 'cylinder '))]
    assert len(shapes) == len(set(shapes)), 'Duplicate shape'
    check_slopes(shapes)
    for line in shapes:
        material = line.split('texture ')[1].split()[0]
        assert (project / 'materials' / f'{material}.toml').is_file(), material
        assert (project / 'textures' / f'{material}.png').is_file(), material
    compiled = json.loads(subprocess.check_output(
        [EDITOR, 'compile-map', '--folder', project.name, '--quality', 'preview', '--json'], cwd=work, text=True,
    ))
    flickers = [warning for warning in compiled['warnings'] if 'flicker' in warning['message']]
    assert not flickers, flickers
    spawns = [line for line in lines if line.startswith('spawn ')]
    world = [line for line in lines if not line.startswith('spawn ')]

    (project / 'scripts/probe.luau').write_text(PROBE)

    def play(spawn, moves, *more):
        path.write_text('\n'.join([world[0], spawn, *world[1:], *more]) + '\n')
        output = subprocess.check_output(
            [EDITOR, 'run-game', '--folder', project.name, '--json', '--moves', json.dumps(moves)],
            cwd=work, text=True,
        )
        return json.loads(output)

    def messages():
        log = max((work / 'logs').glob('*.jsonl'), key=lambda file: file.stat().st_mtime_ns)
        events = [json.loads(line) for line in log.read_text().splitlines()]
        return [event['text'] for event in events if event.get('message') == 'a script says']

    def rests(name):
        """Where an entity that a probe watches came to rest, one after the other."""
        found = [text.split() for text in messages()]
        return [float(offset) for other, offset in found if other == name]

    assert len(spawns) == 11
    for spawn in spawns:
        result = play(spawn, [{'seconds': 1}])
        assert landing(result['start'], float(spawn.split()[4])), spawn
        assert landing(result['after'][0], float(spawn.split()[4])), spawn

    for x in (-11.38, 11.38):
        for y, base, top in [(-10.4, 0, 4.064), (-38, 5.69, 13.818)]:
            spawn = f'spawn at {x} {y} {base} facing -90'
            result = play(spawn, [dict(seconds=1.5, forward=1, pitch=35)])
            assert landing(result['after'][0], top), result

            climb = dict(seconds=.35, forward=1, pitch=35)
            descent = play(spawn, [climb, dict(seconds=.55, forward=-1, pitch=35)])
            assert abs(descent['after'][1]['position'][2] - base) < .01, descent
            jump = play(spawn, [climb, dict(seconds=.25, jump=True)])
            assert jump['after'][1]['position'][1] > y + .5, jump

    tunnel = play('spawn at -4.877 -10.65 0 facing 90', [dict(seconds=2.6, forward=1)])
    assert tunnel['after'][0]['position'][1] > 8, tunnel

    # Climb the northeast stairwell in one run, stopping at each corner.
    moves = []
    for facing, seconds in [(-90, .55), (0, .55), (90, .58), (180, .45)]:
        moves.extend([dict(seconds=seconds, facing=facing, forward=1), dict(seconds=.4)])
    stairs = play('spawn at 17.35 37.5 0', moves)
    for state, height in zip(stairs['after'][1::2], [1.219, 2.438, 3.658, 4.47], strict=True):
        assert landing(state, height), stairs

    for y in (6, 13):
        edge = play(f'spawn at 20 {y} 4.47 facing 0', [dict(seconds=.7, forward=1)])
        state = edge['after'][0]
        assert landing(state, 4.47) and 21.9 < state['position'][0] < 22, edge

    check_lifts(play, rests)
    check_gate(play, rests)
    check_fragile(play)

    for spawn in ['19 -14.9 4.064 facing 90', '-22 -21.6 4.064 facing 90', '-12 24 4.064 facing 0']:
        result = play('spawn at ' + spawn, [dict(seconds=1.6, forward=1)])
        assert landing(result['after'][0], 0), result

    # A second press during the alarm must not start another sequence.
    play('spawn at 0 -57.85 -0.813 facing 90', [
        dict(seconds=.1, use=True, pitch=-20), dict(seconds=.5),
        dict(seconds=.1, use=True, pitch=-20), dict(seconds=26),
    ])
    found = messages()
    assert found == [
        'Satellite Operations: airstrike inbound! Get to the bunker!',
        'Satellite Operations: orbital strike impact!',
        'Satellite Operations: all clear',
    ], found


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as folder:
        check(Path(folder))
