"""Where the F1 25 images are that some native tests read, and what a run without them means.

`game_images.py list [<label>...]` prints a `label|kind|path` line for each image. `game_images.py done <tested> <expected>`
prints how many were tested, as the test's last word on them. The images are kept on the PC with the folder HOME, so
there a test that missed one fails; anywhere else, GitHub included, it was skipped.
"""

import os
import sys

HOME = '/mnt/work/F1'
BUILDS = f'{HOME}/f1-builds'
DUMPS = '/mnt/gaming/EAApp/ai-fix/dumps'

# label: the kind (a PE file, or a flat dump whose file offset is the RVA), the variables that name another file, the path.
IMAGES = {
    'kb': ('pe', ('SWOFTY_KB_EXE', 'SWOFTY_STEAM_EXE', 'SWOFTY_TEST_EXE'),
           f'{BUILDS}/1.0.141.7865-build25251167/F1_25.exe'),
    'steam-1.0.145': ('pe', ('SWOFTY_STEAM_145_EXE', 'SWOFTY_STEAM_1_0_145_EXE'),
                      f'{BUILDS}/1.0.145.2472-build26566308/F1_25.exe'),
    'ea-1.0.141': ('flat', ('SWOFTY_EA_DUMP',), f'{DUMPS}/F1_25.1789128892.110548.mem'),
    'ea-1.0.145': ('flat', ('SWOFTY_EA_145_DUMP',), f'{DUMPS}/F1_25.1794315435.105156.mem'),
}


def kept_here(env=os.environ, home=HOME):
    return not env.get('GITHUB_ACTIONS') and os.path.isdir(home)


def path(label, env=os.environ):
    _, names, default = IMAGES[label]
    return next((env[n] for n in names if env.get(n)), default)


def verdict(tested, expected, kept):
    """The line about the images, and whether the test may pass."""
    line = f'game images tested: {tested} of {expected}'
    if tested == expected:
        return line, True
    if kept:
        return f'FAIL: {line}; they are kept on this PC (native/test/game_images.py)', False
    return f'{line} (the rest skipped)', True


def main(args):
    if args[:1] == ['list'] and all(a in IMAGES for a in args[1:]):
        for label in args[1:] or IMAGES:
            print(f'{label}|{IMAGES[label][0]}|{path(label)}')
        return 0
    if args[:1] == ['done'] and len(args) == 3:
        line, ok = verdict(int(args[1]), int(args[2]), kept_here())
        print(line)
        return 0 if ok else 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
