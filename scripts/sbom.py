"""What is inside a released program, as SPDX 2.3: python3 scripts/sbom.py PROGRAM [--own] > tai.spdx.json

--own is for the command without Rust, which has no library inside.

Names the commit it was built from. The same commit and program give the same bytes.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys

import notices

ROOT = Path(__file__).resolve().parent.parent


def git(*args):
    return sp.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def main():
    program = Path(sys.argv[1])
    if git("status", "--porcelain", "--untracked-files=no"):
        sys.exit("commit your changes first, a list names one commit")
    commit = git("rev-parse", "HEAD")
    sums = {}
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    for part in lock.split("[[package]]")[1:]:
        found = dict(re.findall(r'^(name|version|checksum) = "([^"]+)"', part, re.M))
        if "checksum" in found:
            sums[found["name"], found["version"]] = found["checksum"]
    version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]
    packages = [{
        "SPDXID": "SPDXRef-tai", "name": "tai", "versionInfo": version,
        "downloadLocation": "NOASSERTION", "filesAnalyzed": False, "licenseConcluded": "NOASSERTION",
        "licenseDeclared": "NOASSERTION", "sourceInfo": f"built from git commit {commit}",
        "checksums": [{"algorithm": "SHA256", "checksumValue": hashlib.sha256(program.read_bytes()).hexdigest()}],
    }]
    links = [{"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES", "relatedSpdxElement": "SPDXRef-tai"}]
    if "--own" in sys.argv:
        packages.append({
            "SPDXID": "SPDXRef-unicode", "name": "Unicode Character Database", "versionInfo": "NOASSERTION",
            "downloadLocation": "https://www.unicode.org/ucd/", "filesAnalyzed": False,
            "licenseConcluded": "NOASSERTION", "licenseDeclared": "Unicode-3.0",
        })
        links.append({"spdxElementId": "SPDXRef-tai", "relationshipType": "CONTAINS", "relatedSpdxElement": "SPDXRef-unicode"})
    inside = [] if "--own" in sys.argv else notices.packages()
    for p in sorted(inside, key=lambda p: (p["name"], p["version"])):
        name, number = p["name"], p["version"]
        key = "SPDXRef-" + re.sub(r"[^A-Za-z0-9.-]", "-", f"{name}-{number}")
        packages.append({
            "SPDXID": key, "name": name, "versionInfo": number,
            "downloadLocation": f"https://crates.io/api/v1/crates/{name}/{number}/download",
            "filesAnalyzed": False, "licenseConcluded": "NOASSERTION",
            "licenseDeclared": (p["license"] or "NOASSERTION").replace("/", " OR "),
            "checksums": [{"algorithm": "SHA256", "checksumValue": sums[name, number]}],
            "externalRefs": [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl",
                              "referenceLocator": f"pkg:cargo/{name}@{number}"}],
        })
        links.append({"spdxElementId": "SPDXRef-tai", "relationshipType": "DEPENDS_ON", "relatedSpdxElement": key})
    print(json.dumps({
        "spdxVersion": "SPDX-2.3", "dataLicense": "CC0-1.0", "SPDXID": "SPDXRef-DOCUMENT", "name": f"tai-{version}",
        "documentNamespace": f"urn:tai:{commit}:{packages[0]['checksums'][0]['checksumValue']}",
        "creationInfo": {"created": sp.run(["git", "show", "-s", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ", commit],
                                           cwd=ROOT, env={**os.environ, "TZ": "UTC"}, capture_output=True, text=True, check=True).stdout.strip(),
                         "creators": ["Tool: tai-scripts-sbom"]},
        "packages": packages, "relationships": links,
    }, indent=1))


if __name__ == "__main__":
    main()
