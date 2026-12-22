"""Choose native compilation for comparisons across the change in build defaults."""
import functools
import subprocess


@functools.lru_cache(maxsize=None)
def native_flags(cli):
    # Version 0.0.30 exists with both interfaces. Probe once, outside timed loops.
    help_text = subprocess.check_output([cli, "--help"], text=True, timeout=10)
    usage = next((line for line in help_text.splitlines() if "tai build" in line), "")
    if not usage:
        raise ValueError(f"Cannot determine build mode for {cli}")
    return ("--native", "--release") if "--native" in usage else ("--release",)
