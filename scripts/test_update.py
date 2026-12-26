"""Let an installed test copy of the app update itself, for real.

usage: test_update.py APP PACKAGE ASSET_NAME

APP must be built with `--features test-updates`. PACKAGE is offered to it as
version 9.9.9 from a server on this computer. Passes if the app's program file
is replaced and the new version is running afterwards.
"""
import hashlib, http.server, json, os, subprocess, sys, threading, time

app, package, name = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3]
data = open(package, "rb").read()
digest = lambda b: hashlib.sha256(b).hexdigest()
before = digest(open(app, "rb").read())
tamper = False


class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        base = f"http://127.0.0.1:{self.server.server_port}/"
        if self.path == "/latest":
            asset = {"name": name, "size": len(data), "digest": "sha256:" + digest(data), "browser_download_url": base + "file"}
            body = json.dumps({"tag_name": "v9.9.9", "assets": [asset]}).encode()
        else:
            body = data[:-1] + bytes([data[-1] ^ 1]) if tamper else data
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        print("app asked for", self.path, flush=True)


def running():
    """Process ids running from the app's path."""
    if os.name == "nt":
        cmd = ["powershell", "-NoProfile", "-Command", "Get-Process | Where-Object Path -eq $env:APP | ForEach-Object Id"]
        out = subprocess.run(cmd, capture_output=True, text=True, env={**os.environ, "APP": app}).stdout
    else:
        out = "\n".join(l.split(None, 1)[0] for l in subprocess.run(["ps", "-Ao", "pid=,command="], capture_output=True, text=True).stdout.splitlines() if l.split(None, 1)[-1].startswith(app))
    return [int(p) for p in out.split()]


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
env = {**os.environ, "AMRPDF_UPDATE_FROM": f"http://127.0.0.1:{server.server_port}/", "AMRPDF_UPDATE_AUTO": "1"}

# First a download that was changed on the way: it must be refused.
tamper = True
code = subprocess.run([app], env=env, timeout=120).returncode
assert code == 3 and digest(open(app, "rb").read()) == before, f"changed download wasn't refused (exit {code})"
print("changed download refused", flush=True)

tamper = False
old = subprocess.Popen([app], env=env)
assert old.wait(timeout=180) == 0, "the app failed"
for _ in range(90):
    time.sleep(1)
    try:
        now = digest(open(app, "rb").read())
    except OSError:
        continue  # being replaced
    pids = running()
    if now != before and pids:
        time.sleep(4)
        pids = running()
        assert len(pids) == 1, f"expected one copy of the new version, found {pids}"
        print("updated and running again:", pids)
        break
else:
    sys.exit(f"not updated: file changed={now != before}, running={running()}")
