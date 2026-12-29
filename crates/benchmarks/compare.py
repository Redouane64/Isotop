#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""Counts the instructions that two commits need for the same work.

docs/performance.md says how to run it and what the result means.
"""

import argparse
import datetime
import filecmp
import json
import os
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CRATE = "crates/benchmarks"
OUTPUT = ROOT / "target/benchmarks"
SOURCE = OUTPUT / "source"
# In percent. docs/performance.md has the measurements behind it.
CLEARLY_SLOWER = 5.0


def run(*command, cwd=ROOT, **options):
    done = subprocess.run(
        command, cwd=cwd, check=True, text=True, stdout=subprocess.PIPE, **options
    )
    return done.stdout.strip()


def has_benchmarks(commit):
    return run("git", "ls-tree", "--name-only", commit, f"{CRATE}/Cargo.toml") != ""


def build(commit, name):
    """Both commits are built in the same folder, so that the same code gives
    exactly the same program."""
    run("git", "checkout", "--quiet", "--detach", commit, cwd=SOURCE)
    target = OUTPUT / "build"
    run(
        "cargo", "build", "--release", "--locked", "--package", "benchmarks",
        "--target-dir", str(target), cwd=SOURCE,
    )  # fmt: skip
    return shutil.copy(target / "release/benchmarks", OUTPUT / name)


def count(built):
    # How memory is laid out changes the count a little, and even the length of
    # the program's path moves it. So both run from the same one.
    program = shutil.copy(built, OUTPUT / "program")

    def count_one(name):
        file = OUTPUT / f"{name}.callgrind"
        run(
            "valgrind", "--quiet", "--tool=callgrind", f"--callgrind-out-file={file}",
            "--toggle-collect=isotope_measured_work", program, name,
        )  # fmt: skip
        found = int(re.search(r"^summary: (\d+)", file.read_text(), re.M)[1])
        if found == 0:
            raise SystemExit(f"nothing was counted for {name}")
        return found

    names = run(program, "--list").split()
    # Unlike the time, the counts don't depend on what else is running.
    with ThreadPoolExecutor(len(os.sched_getaffinity(0))) as pool:
        return dict(zip(names, pool.map(count_one, names)))


def percent(before, after):
    return (after / before - 1) * 100


def slower(before, after):
    return {
        name: percent(before[name], count)
        for name, count in after.items()
        if name in before and percent(before[name], count) >= CLEARLY_SLOWER
    }


def table(before, after):
    lines = [
        "| Benchmark | Before | After | Change |",
        "| --- | ---: | ---: | ---: |",
    ]
    found = slower(before, after)
    for name in after | before:
        old, new = before.get(name), after.get(name)
        if old is None:
            change = "new"
        elif new is None:
            change = "removed"
        else:
            change = f"{percent(old, new):+.2f}%"
            if name in found:
                change = f"**{change}, slower**"
        cells = [f"{n / 1e6:,.1f}" if n else "" for n in (old, new)]
        lines.append(f"| {name} | {cells[0]} | {cells[1]} | {change} |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", nargs="?", default="origin/main")
    parser.add_argument("after", nargs="?", default="HEAD")
    arguments = parser.parse_args()
    before, after = (
        run("git", "rev-parse", "--verify", f"{name}^{{commit}}")
        for name in (arguments.before, arguments.after)
    )

    OUTPUT.mkdir(parents=True, exist_ok=True)
    if SOURCE.exists():  # An earlier run was stopped.
        run("git", "worktree", "remove", "--force", str(SOURCE))
    run("git", "worktree", "add", "--quiet", "--force", "--detach", str(SOURCE), after)
    notes = []
    old_program = None
    try:
        if not has_benchmarks(before):
            notes.append("The older commit has no benchmarks to compare with.")
        else:
            try:
                old_program = build(before, "before")
            except subprocess.CalledProcessError:
                # Otherwise the change that repairs `main` could not pass.
                notes.append("The older commit could not be built, so nothing is compared.")
        new_program = build(after, "after")
    finally:
        run("git", "worktree", "remove", "--force", str(SOURCE))

    new = count(new_program)
    if old_program is None:
        old = {}
    elif filecmp.cmp(old_program, new_program, shallow=False):
        old = new
        notes.append("Both commits compile to the same program.")
    else:
        old = count(old_program)
        if run("git", "diff", "--name-only", before, after, "--", CRATE):
            notes.append("The benchmarks changed too, which can explain a difference.")

    found = slower(old, new)
    if not old:
        verdict = "There is nothing to compare with."
    elif found:
        verdict = f"Clearly slower: {', '.join(found)}."
    else:
        verdict = "Nothing is clearly slower."
    report = "\n\n".join(
        [
            "## Performance",
            verdict,
            table(old, new),
            f"Millions of instructions, `{before[:7]}` to `{after[:7]}`. {' '.join(notes)}",
        ]
    )
    print(report)

    result = {
        "time": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "rustc": run("rustc", "--version"),
        "valgrind": run("valgrind", "--version"),
        "before": {"commit": before, "instructions": old},
        "after": {"commit": after, "instructions": new},
    }
    (OUTPUT / "result.json").write_text(json.dumps(result, indent=2) + "\n")

    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a") as file:
            file.write(report + "\n")
    if os.environ.get("GITHUB_ACTIONS"):
        for name, change in found.items():
            print(f"::warning title=Slower::{name} needs {change:.1f}% more instructions")


if __name__ == "__main__":
    main()
