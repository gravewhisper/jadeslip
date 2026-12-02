import importlib
import re
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parent
ROOT = TESTS.parent


def edits(mutation):
    _, file, old, *rest = mutation
    yield file, old
    for extra in rest[3:]:
        if len(extra) == 3:
            yield extra[0], extra[1]
        else:
            yield file, extra[0]


def stale(mutation):
    for file, old in edits(mutation):
        path = ROOT / file
        count = path.read_text(encoding="utf-8").count(old) if path.exists() else 0
        if count != 1:
            yield f"{file} holds the source text {count} times"


def test_filter(mutation):
    if len(mutation) == 5:
        return mutation[4]
    if len(mutation) >= 6 and isinstance(mutation[5], str):
        return mutation[5]
    return None


def lost_test(runner, mutation):
    test = test_filter(mutation)
    if not test:
        return None
    files = runner.paths(mutation)[1:]
    if test.endswith(".mjs"):
        return None if (ROOT / test).exists() else f"no test file {test}"
    for file in files:
        if file.startswith("crates/") and "/src/" in file:
            return None
        if file.endswith(".rs") and any(test in name for name in re.findall(r"\bfn (\w+)", (ROOT / file).read_text())):
            return None
    return f"no test matches {test}"


def main():
    sys.path.insert(0, str(TESTS))
    names = sys.argv[1:] or sorted(path.stem.removeprefix("mutate_") for path in TESTS.glob("mutate_*.py"))
    total = 0
    for name in names:
        runner = importlib.import_module(f"mutate_{name}")
        found = 0
        for mutation in runner.MUTATIONS:
            problems = [*stale(mutation), lost_test(runner, mutation)]
            for problem in filter(None, problems):
                print(f"{name}: {mutation[0]}: {problem}")
            found += any(problems)
        print(f"{name}: {found} stale of {len(runner.MUTATIONS)}")
        total += found
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
