"""Renode capture sequence for JSON Viewer.

Run from xous-dev-toolkit:
    python3 scripts/renode_capture.py --app json-viewer --script ../precursor-json/capture.py

Contract: run(ctl, outdir) -> number of failed steps. The app is already launched.
Not yet run: written against the toolkit's RenodeController API.
"""
import os


def run(ctl, outdir) -> int:
    failures = 0

    def shot(name):
        nonlocal failures
        if not ctl.try_screenshot(os.path.join(outdir, name)):
            failures += 1

    shot("01_input.png")
    ctl.timed_key("F1", after=1.0)       # samples
    shot("02_samples.png")
    ctl.timed_key("Down", after=1.0)     # "Nested"
    ctl.inject_line("")                  # Enter: load + parse
    ctl.sleep(1.0)
    shot("03_tree.png")
    ctl.timed_key("Down", after=1.0)
    ctl.timed_key("Down", after=1.0)
    ctl.timed_key("Right", after=1.0)    # expand
    shot("04_expanded.png")
    ctl.inject_line("")                  # Enter: detail / pretty view
    ctl.sleep(1.0)
    shot("05_detail.png")
    return failures
