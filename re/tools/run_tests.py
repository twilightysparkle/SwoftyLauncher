#!/usr/bin/env python3
"""Runs re/tools/tests with a process per CPU: the same tests as `python3 -m unittest discover -s re/tools/tests`.

run_tests.py [-j N]    N processes at most (default: the CPUs this process may use)

The tests of a class run one after another in one process, except where the class says `split_tests = True`: then each
of its tests may run beside the others, each with a setUpClass of its own. The run fails when a test fails, or when a
test that was found did not run.
"""
import argparse, collections, concurrent.futures, io, os, sys, time, unittest

TESTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'tests')


def flat(suite):
    for t in suite:
        if isinstance(t, unittest.TestSuite):
            yield from flat(t)
        else:
            yield t


def jobs_of(tests):
    """[(name for the loader, ids of its tests)], the classes with tests to share out first."""
    split, whole = [], collections.defaultdict(list)
    for t in tests:
        cls = type(t)
        if getattr(cls, 'split_tests', False):
            split.append((t.id(), [t.id()]))
        else:
            whole[f'{cls.__module__}.{cls.__qualname__}'].append(t.id())
    return split + sorted(whole.items(), key=lambda job: -len(job[1]))


class Result(unittest.TextTestResult):
    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        self.ran = []

    def startTest(self, test):
        super().startTest(test)
        self.ran.append(test.id())


def run(name, ids):
    """Runs one job, the tests `ids`, in a worker: (ids that ran or were skipped, how many were skipped, whether it
    passed, what it printed, seconds)."""
    if TESTS not in sys.path:
        sys.path.insert(0, TESTS)
    began, out = time.monotonic(), io.StringIO()
    suite = unittest.defaultTestLoader.loadTestsFromName(name)
    result = unittest.TextTestRunner(stream=out, resultclass=Result, warnings='default').run(suite)
    skipped = len(result.skipped)
    # A setUpClass or setUpModule that skips stands for all of the job's tests, and none of them starts.
    if any(not isinstance(t, unittest.TestCase) for t, _ in result.skipped):
        result.ran, skipped = ids, len(ids)
    return result.ran, skipped, result.wasSuccessful(), out.getvalue(), time.monotonic() - began


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('-j', type=int, default=len(os.sched_getaffinity(0)) if hasattr(os, 'sched_getaffinity') else os.cpu_count())
    a = ap.parse_args()
    began = time.monotonic()
    tests = list(flat(unittest.defaultTestLoader.discover(TESTS)))
    if not tests:
        sys.exit('run_tests.py: no tests found')
    # The loader's own stand-ins: one fails for a file that cannot be loaded, one skips for a file that skips itself.
    stand_ins = [t for t in tests if type(t).__module__.startswith('unittest.')]
    result = unittest.TextTestRunner(stream=io.StringIO(), resultclass=Result).run(unittest.TestSuite(stand_ins))
    if not result.wasSuccessful():
        sys.exit('\n'.join(['run_tests.py: a test file cannot be loaded', *(text for _, text in result.errors + result.failures)]))
    ran, skipped, failed, times = collections.Counter(result.ran), len(result.skipped), [], []
    with concurrent.futures.ProcessPoolExecutor(max(1, a.j)) as pool:
        waiting = {pool.submit(run, name, ids): name for name, ids in jobs_of(t for t in tests if t not in stand_ins)}
        for job in concurrent.futures.as_completed(waiting):
            ids, skips, passed, printed, seconds = job.result()
            ran.update(ids)
            skipped += skips
            times.append((seconds, waiting[job]))
            if not passed:
                failed.append(waiting[job])
                print(f'FAIL {waiting[job]}\n{printed}', flush=True)
    print('slowest: ' + ', '.join(f'{name} {seconds:.0f}s' for seconds, name in sorted(times, reverse=True)[:8]))
    missing = collections.Counter(t.id() for t in tests) - ran
    if missing:
        print(f'FAIL: {len(missing)} tests did not run: ' + ', '.join(sorted(missing)))
    print(f'Ran {ran.total()} of {len(tests)} tests in {time.monotonic() - began:.0f}s with {a.j} processes (skipped={skipped})')
    sys.exit(1 if failed or missing else 0)


if __name__ == '__main__':
    main()
