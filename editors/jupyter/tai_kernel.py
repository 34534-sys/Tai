#!/usr/bin/env python3
"""Tai in Jupyter. Needs Tai 1.3 and ipykernel, which comes with Jupyter.

    python3 tai_kernel.py install      adds Tai to the list of kernels of this user
    python3 tai_kernel.py uninstall    takes it away again

It starts `tai repl --json` and passes cells on. TAI_BIN says where Tai is, if it is not in PATH.
"""
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading

from ipykernel.kernelapp import IPKernelApp
from ipykernel.kernelbase import Kernel

NAME = "tai"
# How long Tai may take to stop at the end of a round or call, before it is ended.
PATIENCE = 5


def tai():
    return os.environ.get("TAI_BIN") or shutil.which("tai") or "tai"


class TaiKernel(Kernel):
    implementation = "tai"
    implementation_version = "1.3"
    language_info = {
        "name": "tai",
        "mimetype": "text/x-tai",
        "file_extension": ".tai",
        "codemirror_mode": "rust",
        "pygments_lexer": "text",
    }
    banner = "Tai"
    process = None

    def start_tai(self):
        # A stop of the kernel must not reach it, because it would end there.
        apart = (
            {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}
            if os.name == "nt"
            else {"start_new_session": True}
        )
        self.process = subprocess.Popen(
            [tai(), "repl", "--json"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            **apart,
        )
        self.lines = queue.Queue()
        threading.Thread(
            target=self.listen, args=(self.process, self.lines), daemon=True
        ).start()

    @staticmethod
    def listen(process, lines):
        for line in process.stdout:
            lines.put(line.decode("utf-8", "replace"))
        lines.put(None)

    def tell(self, **message):
        self.process.stdin.write((json.dumps(message) + "\n").encode())
        self.process.stdin.flush()

    def end_tai(self):
        if self.process:
            self.process.kill()
            self.process.wait()
            self.process = None

    def show(self, name, text):
        self.send_response(self.iopub_socket, "stream", {"name": name, "text": text})

    def next_line(self, patience=None):
        # Without a limit, some systems do not let Ctrl-C through.
        while True:
            try:
                return self.lines.get(timeout=patience or 1)
            except queue.Empty:
                if patience:
                    raise

    def failed(self, reason):
        content = {"ename": "error", "evalue": reason, "traceback": [reason]}
        self.send_response(self.iopub_socket, "error", content)
        return {"status": "error", "execution_count": self.execution_count, **content}

    def do_execute(self, code, silent, store_history=True, user_expressions=None, allow_stdin=False, **_):
        ok = {
            "status": "ok",
            "execution_count": self.execution_count,
            "payload": [],
            "user_expressions": {},
        }
        if not code.strip():
            return ok
        try:
            if self.process is None or self.process.poll() is not None:
                self.start_tai()
            self.tell(run=code)
        except OSError as e:
            self.process = None
            return self.failed(f"cannot start Tai ({tai()}): {e}. Set TAI_BIN to its place.")
        # Only then the base class passes questions on.
        self._allow_stdin = allow_stdin
        value = error = patience = None
        while True:
            try:
                line = self.next_line(patience)
                if line is None:
                    self.end_tai()
                    return self.failed("Tai ended. The variables are gone, run the cells again.")
                try:
                    message = json.loads(line)
                    if not isinstance(message, dict):
                        raise ValueError
                except ValueError:
                    # From a program that Tai started.
                    message = {"print": line}
                if "ask" in message:
                    if allow_stdin:
                        self.tell(answer=self.raw_input(message["ask"]))
                    else:
                        self.tell(stop=True)
                elif "print" in message and not silent:
                    self.show("stdout", message["print"])
                elif "note" in message and not silent:
                    self.show("stderr", f"note: {message['note']}\n")
                elif "value" in message:
                    value = message
                elif "error" in message:
                    error = message["error"]
                elif "done" in message:
                    break
            except (KeyboardInterrupt, EOFError):
                if patience:
                    continue
                patience = PATIENCE
                self.tell(stop=True)
            except queue.Empty:
                # It waits for something outside, such as a server for its next visitor.
                self.end_tai()
                return self.failed("Tai did not stop, so it was ended. The variables are gone.")
        if error is not None:
            return self.failed(error)
        if value is not None and not silent:
            data = {"text/plain": value["value"]}
            if "svg" in value:
                data["image/svg+xml"] = value["svg"]
            content = {"execution_count": self.execution_count, "data": data, "metadata": {}}
            self.send_response(self.iopub_socket, "execute_result", content)
        return ok

    def do_shutdown(self, restart):
        self.end_tai()
        return {"status": "ok", "restart": restart}


def install():
    from jupyter_client.kernelspec import KernelSpecManager

    with tempfile.TemporaryDirectory() as folder:
        shutil.copy(os.path.abspath(__file__), os.path.join(folder, "tai_kernel.py"))
        place = os.path.join(KernelSpecManager().user_kernel_dir, NAME, "tai_kernel.py")
        spec = {
            "argv": [sys.executable, place, "-f", "{connection_file}"],
            "display_name": "Tai",
            "language": "tai",
        }
        if "TAI_BIN" in os.environ:
            spec["env"] = {"TAI_BIN": os.path.abspath(os.environ["TAI_BIN"])}
        with open(os.path.join(folder, "kernel.json"), "w", encoding="utf-8") as f:
            json.dump(spec, f, indent=1)
        print("installed in", KernelSpecManager().install_kernel_spec(folder, NAME, user=True))


def main():
    if sys.argv[1:] == ["install"]:
        install()
    elif sys.argv[1:] == ["uninstall"]:
        from jupyter_client.kernelspec import KernelSpecManager

        print("removed", KernelSpecManager().remove_kernel_spec(NAME))
    else:
        IPKernelApp.launch_instance(kernel_class=TaiKernel)


if __name__ == "__main__":
    main()
