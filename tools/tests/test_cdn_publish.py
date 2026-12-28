import hashlib
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "release" / "cdn-publish.sh"
NAME = "swofty-launcher-windows.zip"

CURL = r"""#!/usr/bin/env bash
url=${@: -1}
printf '%s\n' "$*" >>"$STUB/args"
case $url in
*latest.json) exit 22 ;;
esac
echo x >>"$STUB/tries"
if [ "$(wc -l <"$STUB/tries")" -le "$MISSES" ]; then
  exit 22
fi
cat "$STUB/served/${url##*/}" 2>/dev/null || cat "$STUB/artefacts/${url##*/}"
"""
SLEEP = '#!/usr/bin/env bash\necho "$1" >>"$STUB/sleeps"\n'
AWS = "#!/usr/bin/env bash\ntrue\n"


class CdnPublish(unittest.TestCase):
    def publish(self, misses, served=None):
        with tempfile.TemporaryDirectory() as tmp:
            stub = Path(tmp)
            for name, text in (("curl", CURL), ("sleep", SLEEP), ("aws", AWS)):
                (stub / name).write_text(text)
                (stub / name).chmod(0o755)
            (stub / "served").mkdir()
            if served is not None:
                (stub / "served" / NAME).write_bytes(served)
            artefacts = stub / "artefacts"
            artefacts.mkdir()
            (artefacts / NAME).write_bytes(b"built")
            sha = hashlib.sha256(b"built").hexdigest()
            (artefacts / "SHA256SUMS").write_text(f"{sha}  {NAME}\n")
            env = dict(os.environ, PATH=f"{stub}:{os.environ['PATH']}", STUB=str(stub), MISSES=str(misses))
            env.update({k: "x" for k in ("R2_ACCESS_KEY_ID", "R2_SECRET_ACCESS_KEY", "R2_ENDPOINT", "R2_BUCKET")})
            # A pre-release tag stops after the uploads are verified.
            run = subprocess.run(
                ["bash", str(SCRIPT), "v1.0.0-test", str(artefacts)], env=env, capture_output=True, text=True, timeout=60
            )
            sleeps = stub / "sleeps"
            waits = [int(x) for x in sleeps.read_text().split()] if sleeps.exists() else []
            tries = (stub / "tries").read_text().split()
            self.args = (stub / "args").read_text().splitlines()
            return run, waits, len(tries)

    def test_waits_past_eight_minutes_in_growing_steps(self):
        run, waits, _ = self.publish(misses=12)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertGreater(sum(waits), 480)
        self.assertEqual(waits, sorted(waits))

    def test_gives_up_after_ten_minutes_and_says_so(self):
        run, waits, _ = self.publish(misses=1000)
        self.assertNotEqual(run.returncode, 0)
        self.assertEqual(sum(waits), 600)
        self.assertIn("still could not be downloaded after 10 minutes", run.stderr)

    def test_a_stalled_download_cannot_hang_the_publish(self):
        self.publish(misses=0)
        downloads = [a for a in self.args if "latest.json" not in a]
        self.assertTrue(downloads)
        for args in downloads:
            self.assertIn("--connect-timeout 30 --speed-limit 10240 --speed-time 60", args)

    def test_a_wrong_sum_fails_at_once(self):
        run, waits, tries = self.publish(misses=0, served=b"other")
        self.assertNotEqual(run.returncode, 0)
        self.assertEqual((waits, tries), ([], 1))
        self.assertIn("expected", run.stdout)


if __name__ == "__main__":
    unittest.main()
