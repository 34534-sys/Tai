"""Pack Tai for this system, then install the archive and use it like a new user.

Usage: python3 scripts/package.py TAI OUT [--core] [--old PATH_OF_AN_OLDER_TAI]

TAI is the command without Rust, from scripts/make_tool.py. --core says that it is the Rust core.

Writes OUT/tai-<version>-<system>.zip (.tar.gz on Linux) and its .sha256. The trial runs in
an empty home folder with a minimal PATH and never touches the Tai of this computer.
"""
import gzip
import hashlib
import http.server
import io
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess as sp
import sys
import tarfile
import tempfile
import threading
import urllib.request
import zipfile

import version as version_file

ROOT = Path(__file__).resolve().parent.parent
WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
CPU = {"AMD64": "x86_64", "aarch64": "arm64"}.get(platform.machine(), platform.machine())
SYSTEM = f"{'windows' if WINDOWS else 'macos' if MAC else 'linux'}-{CPU}"
EXE = ".exe" if WINDOWS else ""
FILES = ["install.ps1" if WINDOWS else "install.sh", "main.tai", "README.md", "README-EN.md", "START-EN.md", "START-TH.md",
         "LANGUAGE-TH.md", "CHANGELOG.md", "MIGRATION.md", "SECURITY.md", "docs/REFERENCE-TH.md",
         "docs/STABILITY-TH.md", "docs/SECURITY-CONTRACT-TH.md", "docs/THREATS-TH.md", "editors/jupyter/tai_kernel.py", "LICENSE", "THIRD-PARTY.txt"]


def pack(tai, version, out, core):
    """Same files in, same bytes out: order, dates and permissions are fixed."""
    name = f"tai-{version}-{SYSTEM}"
    files = {f"tai{EXE}": Path(tai).read_bytes(), "tai.vsix": (ROOT / "editors/vscode/tai.vsix").read_bytes()}
    for path in FILES:
        if path == "LICENSE" and not (ROOT / path).exists():
            assert "-" in version, "choose a LICENSE before a stable version"
            print("no LICENSE yet: for testers, not for the public")
            continue
        from_file = "THIRD-PARTY-OWN.txt" if path == "THIRD-PARTY.txt" and not core else path
        files[path] = (ROOT / from_file).read_bytes()
    tracked = sp.run(["git", "ls-files", "-z", "examples"], cwd=ROOT, capture_output=True, check=True).stdout
    for path in tracked.decode().split("\0"):
        if path:
            files[path] = (ROOT / path).read_bytes()
    # A link in a guide leads to a file of the package or to the web.
    for path, data in files.items():
        for link in re.findall(r"\]\(([^)#\s]+)", data.decode("utf-8")) if path.endswith(".md") else []:
            inside = os.path.normpath(os.path.join(os.path.dirname(path), link)).replace(os.sep, "/")
            assert "://" in link or inside in files, f"{path} links to {link}, which is not in the package"
    out.mkdir(parents=True, exist_ok=True)
    archive = out / (name + (".tar.gz" if SYSTEM.startswith("linux") else ".zip"))
    runs = {f"tai{EXE}", "install.sh"}
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for path, data in sorted(files.items()):
                info = zipfile.ZipInfo(f"{name}/{path}", (2026, 1, 1, 0, 0, 0))
                info.create_system = 3
                info.external_attr = (0o100755 if path in runs else 0o100644) << 16
                info.compress_type = zipfile.ZIP_DEFLATED
                z.writestr(info, data)
    else:
        with open(archive, "wb") as raw, gzip.GzipFile("", "wb", 9, raw, mtime=0) as packed:
            with tarfile.open(fileobj=packed, mode="w") as z:
                for path, data in sorted(files.items()):
                    info = tarfile.TarInfo(f"{name}/{path}")
                    info.size, info.mode = len(data), 0o755 if path in runs else 0o644
                    z.addfile(info, io.BytesIO(data))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(f"{archive}.sha256").write_bytes(f"{digest}  {archive.name}\n".encode())
    return archive


class Trial:
    def __init__(self, folder, version, old):
        self.folder, self.version, self.old = folder, version, old
        self.home = folder / "บ้าน ใหม่"
        self.home.mkdir()
        self.bin = self.home / ("AppData/Local/Programs/Tai" if WINDOWS else ".local/bin")
        if WINDOWS:
            keep = ("SystemRoot", "SystemDrive", "ComSpec", "PATHEXT", "PROCESSOR_ARCHITECTURE")
            self.env = {k: os.environ[k] for k in keep if k in os.environ}
            system = Path(os.environ["SystemRoot"]) / "System32"
            self.shell = str(system / "WindowsPowerShell/v1.0/powershell.exe")
            self.env.update(PATH=f"{system};{os.environ['SystemRoot']}", USERPROFILE=str(self.home),
                            LOCALAPPDATA=str(self.home / "AppData/Local"), APPDATA=str(self.home / "AppData/Roaming"),
                            TEMP=str(folder), TMP=str(folder))
        else:
            self.env = {"HOME": str(self.home), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "SHELL": "/bin/zsh",
                        "LANG": "en_US.UTF-8", "TMPDIR": str(folder)}
            # As on a Mac without the developer tools.
            self.env["DEVELOPER_DIR"] = str(folder / "no developer tools")

    def run(self, *command, cwd=None, ok=True, env=None, stdin=None):
        done = sp.run([str(c) for c in command], cwd=cwd or self.home, env={**self.env, **(env or {})},
                      stdout=sp.PIPE, stderr=sp.STDOUT, stdin=stdin or sp.DEVNULL, timeout=120)
        said = done.stdout.decode("utf-8", "replace").replace("\r\n", "\n")
        assert (done.returncode == 0) == ok, f"{command} ended with {done.returncode}:\n{said}"
        return said

    def installer(self, package, *options, ok=True, env=None):
        if WINDOWS:
            return self.run(self.shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                            package / "install.ps1", *options, ok=ok, env=env)
        return self.run("/bin/bash", package / "install.sh", *options, ok=ok, env=env)

    def tai(self, *arguments, **options):
        # A new terminal: only the installer said where tai is.
        path = f"{self.bin}{os.pathsep}{self.env['PATH']}"
        return self.run(self.bin / f"tai{EXE}", *arguments, env={"PATH": path}, **options)

    def unpack(self, archive, folder):
        folder.mkdir()
        if WINDOWS:
            self.run(self.shell, "-NoProfile", "-Command",
                     f"Expand-Archive -LiteralPath '{archive}' -DestinationPath '{folder}'")
        else:
            self.run(*(["unzip", "-q", archive, "-d", folder] if archive.suffix == ".zip" else
                       ["tar", "-xzf", archive, "-C", folder]))
        return folder / re.sub(r"\.(zip|tar\.gz)$", "", archive.name)

    def install(self, package):
        here, wanted = self.bin / f"tai{EXE}", f"Tai Core {self.version}"
        self.bin.mkdir(parents=True)
        other = shutil.which("whoami") if WINDOWS else "/usr/bin/true"
        shutil.copy(other, here)
        stranger = here.read_bytes()
        assert "another program" in self.installer(package, ok=False)
        assert "another program" in self.installer(package, "-Uninstall" if WINDOWS else "--uninstall", ok=False)
        assert here.read_bytes() == stranger
        here.unlink()
        if self.old:
            shutil.copy(self.old, here)
        elif not MAC:
            # Bytes after the end change the file and not the program.
            here.write_bytes((package / f"tai{EXE}").read_bytes() + b"older")
            here.chmod(0o755)
        older = here.exists() and (self.tai("--version").strip(), here.read_bytes())
        said = self.installer(package)
        assert f"Installed {wanted}" in said, said
        assert self.tai("--version").strip() == wanted
        assert "already installed" in self.installer(package)
        back = "-Rollback" if WINDOWS else "--rollback"
        if older:
            assert f"Now using {older[0]}" in self.installer(package, back)
            assert here.read_bytes() == older[1]
            assert f"Now using {wanted}" in self.installer(package, back)
        else:
            assert "no version before" in self.installer(package, back, ok=False)
        assert here.read_bytes() == (package / f"tai{EXE}").read_bytes()
        assert not [p for p in self.bin.iterdir() if p.name not in (here.name, f"tai.previous{EXE}")]
        print("installed, refused another program, upgraded" + (f" from {older[0]}, went back" if older else ""))

    def lessons(self, package):
        work = self.home / "งานแรก ของฉัน"
        shutil.copytree(package, work)
        assert self.tai("main.tai", cwd=work).rstrip().endswith("60")
        hello = self.tai("examples/greeting.tai", cwd=work)
        assert "ยอดรวม 60 บาท" in hello
        self.tai("build", "examples/greeting.tai", "-o", "hello" + EXE, cwd=work)
        # The program needs neither Tai nor its source.
        alone = self.folder / f"alone{EXE}"
        shutil.move(work / ("hello" + EXE), alone)
        assert self.run(alone, cwd=self.folder) == hello
        for lesson in re.findall(r"(?s)```tai\n(.*?)```", (work / "START-TH.md").read_text(encoding="utf-8")):
            (work / "lesson.tai").write_text(lesson, encoding="utf-8")
            self.tai("check", "lesson.tai", cwd=work)
            self.tai("lesson.tai", cwd=work)
        print("lessons of START-TH.md run and a built program works without Tai")

    def project(self):
        self.tai("new", "numbers", "--lib")
        self.tai("new", "demo", "--studio")
        demo = self.home / "demo"
        assert "1 passed, 0 failed" in self.tai("test", cwd=demo)
        assert "6 จาก 6" in self.tai("run", cwd=demo)
        self.tai("add", "../numbers", cwd=demo)
        self.tai("lock", "--check", cwd=demo)
        self.tai("vendor", cwd=demo)
        self.tai("build", "-o", "studio" + EXE, cwd=demo)
        for command in ([self.bin / f"tai{EXE}", "run", "--", "web", "0"], [demo / ("studio" + EXE), "web", "0"]):
            server = sp.Popen([str(c) for c in command], cwd=demo, env=self.env, stdout=sp.DEVNULL, stderr=sp.PIPE)
            try:
                line = server.stderr.readline().decode("utf-8")
                port = int(re.search(r"127\.0\.0\.1:(\d+)", line)[1])
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/results", timeout=20) as reply:
                    results = json.load(reply)
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=20) as reply:
                    assert "<table" in reply.read().decode("utf-8")
            finally:
                server.kill()
                server.wait()
        assert results, "no results"
        self.run(demo / ("studio" + EXE), cwd=demo)
        print("a new Studio project is tested, trained, locked, built and served")

    def download(self, archive):
        """The same installer, fed by a web server that stands in for the release page."""
        folder, version = archive.parent, self.version

        class Site(http.server.SimpleHTTPRequestHandler):
            def do_HEAD(self):
                self.do_GET()

            def do_GET(self):
                if self.path == "/latest":
                    self.send_response(302)
                    self.send_header("Location", f"/tag/v{version}")
                    self.end_headers()
                    return
                name = self.path.rsplit("/", 1)[-1]
                data = b"page"
                if self.path.startswith(f"/download/v{version}/"):
                    data = (folder / name).read_bytes()
                    if broken and not name.endswith(".sha256"):
                        data = data[:-1] + b"?"
                self.send_response(200)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                if self.command == "GET":
                    self.wfile.write(data)

            def log_message(self, *_):
                pass

        broken = True
        site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
        threading.Thread(target=site.serve_forever, daemon=True).start()
        env = {"TAI_SITE": f"http://127.0.0.1:{site.server_port}"}

        def fetch(ok):
            if WINDOWS:
                script = f"Get-Content -Raw -Encoding UTF8 '{ROOT / 'install.ps1'}' | Invoke-Expression"
                return self.run(self.shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command",
                                f"$ErrorActionPreference = 'Stop'; {script}", ok=ok, env=env)
            with open(ROOT / "install.sh", "rb") as script:
                return self.run("/bin/bash", ok=ok, env=env, stdin=script)

        assert "does not match its SHA-256" in fetch(False)
        assert not (self.bin / f"tai{EXE}").exists()
        broken = False
        assert f"Installed Tai Core {version}" in fetch(True)
        assert self.tai("--version").strip() == f"Tai Core {version}"
        site.shutdown()
        print("downloaded, checked and installed, and a damaged download was refused")

    def remove(self, package):
        said = self.installer(package, "-Uninstall" if WINDOWS else "--uninstall")
        assert "Removed Tai" in said and not (self.bin / f"tai{EXE}").exists()
        assert (self.home / "demo/studio.sqlite").exists()


def main():
    tai, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    if not tai.is_file():
        tai = tai.with_suffix(EXE)
    more = sys.argv[3:]
    core = "--core" in more
    old = Path(more[more.index("--old") + 1]).resolve() if "--old" in more else None
    if MAC:
        sp.run(["codesign", "--verify", "--strict", tai], check=True)
    if WINDOWS:
        assert b"vcruntime140" not in tai.read_bytes().lower(), "tai.exe needs the Visual C++ runtime"
    version = version_file.check()
    said = sp.run([tai, "--version"], capture_output=True, text=True, check=True).stdout.strip()
    assert said == f"Tai Core {version}", f"{tai} is {said}, the source is {version}"
    # Text of the Rust library, which every program of rustc has.
    assert core == (b"library/core/src" in tai.read_bytes() or b"/rustc/" in tai.read_bytes()), "--core is for the Rust core, and only for that"
    archive = pack(tai, version, out, core)
    print(f"{archive.name} {archive.stat().st_size:,} bytes")
    folder = Path(tempfile.mkdtemp(prefix="tai ทดลอง ")).resolve()
    try:
        trial = Trial(folder, version, old)
        package = trial.unpack(archive, trial.folder / "unpacked")
        trial.install(package)
        trial.lessons(package)
        trial.project()
        trial.remove(package)
        trial.download(archive)
        trial.installer(package, "-Uninstall" if WINDOWS else "--uninstall")
    finally:
        # Windows may hold a program for a moment after it ended.
        shutil.rmtree(folder, ignore_errors=True)
    print("package works")


if __name__ == "__main__":
    main()
