# Performance

Every [batch of work](../AGENTS.md#work-in-batches) that changes more than documentation is compared with `main` when its pull request is marked ready, so that a slowdown is noticed before the merge. The `Performance` check on GitHub shows the result in its summary, and a warning for everything that became clearly slower. It never fails because of a slowdown, since a new feature may be worth its cost. Whoever reviews the change decides.

## Compare two versions

    crates/benchmarks/compare.py                     # your last commit with origin/main
    crates/benchmarks/compare.py BEFORE AFTER        # any two commits

This needs Linux, Python and Valgrind (`sudo apt-get install valgrind libasound2-dev`). It compares commits, so commit your work first. It takes a few minutes, mostly for building, and leaves the result in `target/benchmarks/result.json`.

To see quickly how long the work takes on your own computer, on any system:

    cargo run --release -p benchmarks                # everything
    cargo run --release -p benchmarks -- movement    # one benchmark

## What is measured

| Benchmark | Work |
| --- | --- |
| `map-read` | Read a map and prepare it for collisions |
| `map-light` | Turn a small map into triangles and calculate its light in full quality, on a single thread |
| `map-visibility` | Find what can be seen from where in a map with 50 rooms |
| `movement` | 16 players run, jump and bump into each other |
| `movement-field` | 32 players run over an open field with 6,401 shapes |
| `entities` | Run the logic of 2,000 entities |
| `messages` | Write and read what a full server and its players send each other |
| `encryption` | Encrypt and decrypt what a full server and its players send each other in one second |
| `multiplayer` | A server and 8 clients play together on a bad connection |
| `resting` | A server with 600 crates that nobody touches, and four trains that carry and push eight more |
| `trains` | A server with four trains of ten wagons, and 16 players who walk in them, on a bad connection |
| `pieces-field` | 256 broken pieces fall onto a field with 6,401 shapes and come to rest |
| `drawing` | Draw a map and 16 players with the CPU renderer |
| `drawing-rooms` | Draw the visible part of a map with 50 rooms |
| `poses-field` | Find the light on 32 players in a smaller field with 257 shapes |
| `sounds` | Mix one second of 64 sounds around a listener who turns |
| `echo` | The same in a huge hall |

They use their own maps, so that a change to a map of the game does not look like a change in speed.

Calculating light is by far the most work, so `map-light` has only a small hall with one lamp, and the maps of the two that draw have no lamps. A slowdown that only appears with many shapes or lamps therefore shows up less, or not at all.

## Why it counts instructions

Time depends on what else the computer is doing. Valgrind instead counts the instructions that the processor carries out, which hardly changes. These are the differences we measured, on a shared 4-core machine in December 2026, where there was no real one:

| Method | Largest false difference |
| --- | --- |
| Time, median of 5 alternating runs of each version, 30 comparisons | 29% |
| Time, fastest of 5 alternating runs of each version, 30 comparisons | 13% |
| Instructions, the same program again | below 0.01% |
| Instructions, after a change elsewhere in the code or in memory | 2.9% |

The last one comes from the compiler and from where things land in memory. A benchmark therefore counts as clearly slower from 5%. Smaller differences are in the table but give no warning. Several small ones in a row can add up, which is what the kept results are for.

What this cannot see:

- **Waiting**, such as for a file, a lock or a timer.
- **Slow memory.** An instruction that waits for memory counts the same as one that does not.
- **Other threads.** Only the thread that starts the work is counted. Work that moves to another thread looks as if it became free.
- **The graphics card**, the sound device, and the time a player really waits for a picture.
- Anything that these benchmarks do not do.

To see which module of a game takes the time on your own computer, and which frames are slow, play one of its maps with [`measure-game`](commands.md#where-the-time-goes).

`cargo bench -p world` does look at the time: it fails if 10,000 entities need more than 2 ms.

To see how long 32 characters of 5,000 triangles and 64 bones take with each renderer, in 1280 x 720:

    cargo test --release -p isotope_editor --test backends -- --ignored --nocapture time_of_32_characters

`time_of_water` in its place compares a pool with the same pool without water, and with glass instead. `time_of_8000_panes` counts the draw calls for many panes of glass in two colors. `time_of_moving_lights` lights a whole picture with up to 8 [lights that move](maps.md#lights-that-move).

On a shared 4-core Linux machine without a graphics card, in January 2027, a picture with OpenGL took 2.8 ms without such lights, 3.4 ms with one, 4.5 ms with 4 and 5.8 ms with 8. That is the most they can cost there, because every light reached every pixel. Nobody has measured it on a graphics card yet.

`time_of_backs` draws 500 columns of 5,000 triangles, once with the [backs of their triangles](models.md#both-sides-of-thin-parts). On the same machine, that took 295 ms instead of 193 ms with OpenGL, and 541 ms instead of 389 ms with `soft`: about half as long again. This is why an import leaves out backs that nobody can see, so closed models cost what they did before, whatever Blender asks for.

## Scripts from a server

Scripts that came with a game from a server run in [a restricted process](multiplayer-security.md#scripts-from-a-server). This is what the view scripts and the pistol of `examples/showcase` took in January 2027, on a shared 4-core Linux machine, each as the median and as the slowest of 100:

| | In the game | In the restricted process |
| --- | --- | --- |
| Both view scripts, at most 60 times a second | 0.04 ms, 0.10 ms | 0.25 ms, 0.68 ms |
| The pistol, for one command of its player | 0.03 ms, 0.09 ms | 0.14 ms, 0.45 ms |
| To start, once for each game | | about 5 ms |

So a picture takes about 0.3 milliseconds longer, of the 16.7 that it has at 60 pictures a second. The client runs the commands again that the server has not confirmed yet, and each adds a tenth of a millisecond: about one millisecond with a tenth of a second to the server.

Most of this is the way to the other process. `cargo test -p script_process -- time_of_a_call` measures it alone. A call of a script that calls 20 functions of the engine took 0.07 ms on Linux, 0.11 to 0.22 ms on Windows and 0.15 ms on macOS, instead of 0.001 to 0.005 ms.

## Read the trend

Each run keeps `result.json` as the artifact `performance` for 90 days. `before` is `main` at that moment and `after` is the pull request merged into it, so the `before` values in order of time are the history of `main`. They are empty where `main` did not build:

    for run in $(gh run list --workflow performance.yml --limit 50 --json databaseId --jq '.[].databaseId'); do
      gh run download "$run" --name performance --dir "results/$run"
    done
    jq -rs 'sort_by(.time)[] | [.time, .before.commit[:7], (.before.instructions | to_entries[] | "\(.key)=\(.value)")] | @tsv' results/*/result.json

- A merge appears in the history when the next batch is checked. Nothing runs on `main` itself, which saves Actions minutes.
- GitHub deletes the artifacts after 90 days. Older numbers can be calculated again, because the same Rust version gives the same counts, also on another computer: compare the two commits you are interested in. This works back to the commit that added the benchmarks.
- A new version of Rust can change all counts at once: 1.101 made `movement` 13% lighter. Each result names its version, and both sides of one comparison always use the same.

## Add a benchmark

Add a function to `crates/benchmarks/src/work.rs` and its name to the list in `main.rs`. It prepares everything and returns the work to measure, which should:

- do the same every time, without the clock or chance,
- take about 5 to 200 ms, because Valgrind makes it some 50 times slower. That includes the preparation, although it is not counted,
- check its result, so that it can't get faster by doing nothing.

A new benchmark is compared from the next batch on. Changing an old one makes its numbers jump, and the report says so.
