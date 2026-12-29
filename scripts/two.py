"""What the checks that compare two commands share: the same words for the same place on every system."""
import os, re, shutil, stat
from pathlib import Path

WINDOWS = os.name == "nt"


def little(**more):
    """Next to nothing from this computer: no program can be found that a check does not name."""
    kept = ("SYSTEMROOT", "TEMP", "TMP", "LOCALAPPDATA", "USERPROFILE") if WINDOWS else ()
    return {**{n: os.environ[n] for n in kept if n in os.environ}, **more}


def plain_places(said, folder, name="HERE"):
    """Windows has many names for one folder: the core says \\\\?\\C:\\a, the other one C:/a."""
    if WINDOWS:
        said = said.replace("\\\\\\\\?\\\\", "").replace("\\\\?\\", "")
    ways = {str(folder), os.path.realpath(folder)}
    ways |= {x.replace("\\", "/") for x in ways} | {x.replace("\\", "\\\\") for x in ways}
    for x in sorted(ways, key=len, reverse=True):
        said = said.replace(x, name)
    if WINDOWS:
        said = re.sub(name + r"""[^\n"':,]*""", lambda m: m[0].replace("\\\\", "/").replace("\\", "/"), said)
    return said


def remove(folder):
    """Also what Git makes, which Windows does not delete as long as it cannot be written."""

    def again(what, path, _):
        os.chmod(path, stat.S_IWRITE | stat.S_IREAD)
        what(path)

    if Path(folder).exists():
        shutil.rmtree(folder, onerror=again)
