"""The version of Tai, in every place that names it.

Usage: python3 scripts/version.py          check that all places agree
       python3 scripts/version.py 1.0.0    write it everywhere and pack the editor extension again

CHANGELOG.md may begin with changes that no version has yet, under the heading UNRELEASED. Writing
a version makes that heading the one of the version.
"""
from pathlib import Path
import re
import sys
import zipfile

ROOT = Path(__file__).resolve().parent.parent
EDITOR = ROOT / "editors/vscode"
PLACES = {
    "Cargo.toml": r'(?m)^version = "(.+)"',
    "Cargo.lock": r'name = "tai"\nversion = "(.+)"',
    "README.md": r"(?m)^# Tai (\S+)",
    "README-EN.md": r"(?m)^# Tai (\S+)",
    "START-TH.md": r"(?m)^# .*Tai (\d\S*)",
    "START-EN.md": r"(?m)^# .*Tai (\d\S*)",
    "LANGUAGE-TH.md": r"(?m)^# .*Tai (\d\S*)",
    "CHANGELOG.md": r"(?m)^## (\d\S*)",
    # What the command without Rust says. It has no Cargo.toml.
    "code/package.tai": r'(?m)^fn tai_version\(\) -> String = "(.+)"',
    "docs/THREATS-TH.md": r"(?m)^ใช้กับ (\d\S*)",
}
UNRELEASED = "ยังไม่ออกรุ่น"
# Editors allow no "-rc.1" in the version of an extension.
EXTENSION = {
    "editors/vscode/extension/package.json": r'"version": "(.+)"',
    "editors/vscode/extension/package-lock.json": r'"version": "(.+)"',
    "editors/vscode/extension.vsixmanifest": r'Id="tai-language" Version="(.+?)"',
}


def read(path):
    return (ROOT / path).read_bytes().decode("utf-8")


def unreleased(changes):
    """The first heading, when it is that of changes without a version."""
    first = re.search(r"(?m)^## (.+)$", changes)
    return first if first and first[1] == UNRELEASED else None


def check():
    """The version, when all places agree."""
    version = re.search(PLACES["Cargo.toml"], read("Cargo.toml"))[1]
    wrong = []
    for places, wanted in ((PLACES, version), (EXTENSION, version.split("-")[0])):
        for path, pattern in places.items():
            if path == "CHANGELOG.md" and unreleased(read(path)):
                continue
            found = re.search(pattern, read(path))
            if not found or found[1] != wanted:
                wrong.append(f"{path} says {found and found[1]}, not {wanted}")
    with zipfile.ZipFile(EDITOR / "tai.vsix") as packed:
        for file in sorted((EDITOR / "extension").iterdir()):
            if packed.read(f"extension/{file.name}") != file.read_bytes():
                wrong.append(f"tai.vsix has another {file.name}")
    assert not wrong, "\n".join(wrong)
    return version


def write(version):
    for places, new in ((PLACES, version), (EXTENSION, version.split("-")[0])):
        for path, pattern in places.items():
            text = read(path)
            found = path == "CHANGELOG.md" and unreleased(text) or re.search(pattern, text)
            text = text[:found.start(1)] + new + text[found.end(1):]
            if path.endswith("package-lock.json"):
                # The root package appears twice.
                second = re.compile(pattern).search(text, found.end(1) + 9)
                text = text[:second.start(1)] + new + text[second.end(1):]
            (ROOT / path).write_bytes(text.encode("utf-8"))
    pack_extension()


def pack_extension():
    """The libraries of the extension come from the package before; its own files from the folder."""
    archive = EDITOR / "tai.vsix"
    with zipfile.ZipFile(archive) as old:
        files = {n: old.read(n) for n in old.namelist() if "/node_modules/" in n and not n.endswith("/")}
    files["[Content_Types].xml"] = (EDITOR / "[Content_Types].xml").read_bytes()
    files["extension.vsixmanifest"] = (EDITOR / "extension.vsixmanifest").read_bytes()
    for file in (EDITOR / "extension").iterdir():
        if file.is_file():
            files[f"extension/{file.name}"] = file.read_bytes()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as new:
        for name, data in sorted(files.items()):
            info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            info.compress_type, info.external_attr = zipfile.ZIP_DEFLATED, 0o100644 << 16
            new.writestr(info, data)


if __name__ == "__main__":
    if sys.argv[1:]:
        assert re.fullmatch(r"\d+\.\d+\.\d+(-[a-z]+\.\d+)?", sys.argv[1]), "expected a version such as 1.0.0-rc.1"
        write(sys.argv[1])
    print("Tai", check(), "with changes that have no version yet" if unreleased(read("CHANGELOG.md")) else "")
