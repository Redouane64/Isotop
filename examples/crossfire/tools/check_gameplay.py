"""Run after cargo build --release -p isotope_editor. Only a temporary copy is edited."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from build_map import build, overlaps, subtract

PROJECT = Path(__file__).resolve().parents[1]
EDITOR = PROJECT.parents[1] / 'target/release/isotope-editor'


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


def check(work):
    project = work / 'crossfire'
    shutil.copytree(PROJECT, project)
    path = project / 'maps/start.map'
    lines = path.read_text().splitlines()
    assert build(lines) == lines, 'Overlapping static box faces'
    shapes = [line for line in lines if line.startswith(('box ', 'wedge ', 'cylinder '))]
    assert len(shapes) == len(set(shapes)), 'Duplicate shape'
    check_slopes(shapes)
    for line in shapes:
        material = line.split('texture ')[1].split()[0]
        assert (project / 'materials' / f'{material}.toml').is_file(), material
        assert (project / 'textures' / f'{material}.png').is_file(), material
    spawns = [line for line in lines if line.startswith('spawn ')]
    world = [line for line in lines if not line.startswith('spawn ')]

    def play(spawn, moves):
        path.write_text('\n'.join([world[0], spawn, *world[1:]]) + '\n')
        output = subprocess.check_output(
            [EDITOR, 'run-game', '--folder', project.name, '--json', '--moves', json.dumps(moves)],
            cwd=work, text=True,
        )
        return json.loads(output)

    def landing(state, height):
        return state['on_ground'] and abs(state['position'][2] - height) < .01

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

    lifts = [
        (8.128, 1.625, 4.064, 8.534),
        (17.88, 26, 4.47, 8.128),
        (-21.13, 32, 4.064, 8.128),
        (-8.128, 34, 4.064, 8.128),
    ]
    for x, y, base, top in lifts:
        result = play(f'spawn at {x} {y} {base}', [dict(seconds=3), dict(seconds=7)])
        up, down = result['after']
        assert landing(up, top) and landing(down, base), result

    for spawn in ['19 -14.9 4.064 facing 90', '-22 -21.6 4.064 facing 90', '-12 24 4.064 facing 0']:
        result = play('spawn at ' + spawn, [dict(seconds=1.6, forward=1)])
        assert landing(result['after'][0], 0), result

    # A second press during the alarm must not start another sequence.
    play('spawn at 0 -57.85 -0.813 facing 90', [
        dict(seconds=.1, use=True, pitch=-20), dict(seconds=.5),
        dict(seconds=.1, use=True, pitch=-20), dict(seconds=26),
    ])
    log = max((work / 'logs').glob('*.jsonl'), key=lambda file: file.stat().st_mtime_ns)
    events = [json.loads(line) for line in log.read_text().splitlines()]
    messages = [event['text'] for event in events if event.get('message') == 'a script says']
    assert messages == [
        'Satellite Operations: airstrike inbound! Get to the bunker!',
        'Satellite Operations: orbital strike impact!',
        'Satellite Operations: all clear',
    ], messages


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as folder:
        check(Path(folder))
