"""Makes the command tai without Rust, for this computer: python3 scripts/make_tool.py TAI OUT

TAI is the Rust core or an earlier tai. It makes the maker, and that the command, each three times,
until two in a row are the same bytes. On Windows a small program in place of realpath needs rustc.
check_system.py does the same and then tries what was made.
"""
from pathlib import Path
import shutil
import sys
import tempfile

import check_system


def main():
    tai, out = (Path(x).resolve() for x in sys.argv[1:3])
    if not tai.is_file():
        tai = tai.with_suffix(check_system.END)
    if check_system.END and not out.suffix:
        out = out.with_suffix(check_system.END)
    work = Path(tempfile.mkdtemp(prefix="tai-make-")).resolve()
    try:
        making = check_system.Making(work)
        maker = work / f"made{check_system.END}"
        check_system.itself(tai, maker, making, work)
        check_system.command(out, making, maker, work)
        made = out.read_bytes()
        for place in (str(Path.home()), str(work), str(check_system.HOME)):
            for text in (place, place.replace("\\", "/")):
                assert text.encode() not in made, f"the command contains {text}"
    finally:
        check_system.remove(work)


if __name__ == "__main__":
    main()
