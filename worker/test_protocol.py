"""Worker protocol test. Usage: python test_protocol.py <folder_with_jpeg_previews>"""
import json
import os
import statistics
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
folder = sys.argv[1]
files = sorted(os.listdir(folder), key=lambda n: int(os.path.splitext(n)[0]))[int(os.environ.get("START", "0")):][:int(os.environ.get("N", "30"))]

p = subprocess.Popen([sys.executable, "-X", "utf8", os.path.join(here, "analyze.py")],
                     # stderr to a file, NOT to DEVNULL: MediaPipe on Windows crashes without a proper stderr
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=open(os.path.join(tempfile.gettempdir(), "restcull_worker_test.log"), "w"),
                     text=True, encoding="utf-8")
ready = json.loads(p.stdout.readline())
assert ready.get("ready") is True, ready
has_compo = ready.get("compo", False)


def call(obj):
    p.stdin.write((obj if isinstance(obj, str) else json.dumps(obj)) + "\n")
    p.stdin.flush()
    return json.loads(p.stdout.readline())


# error cases: the worker must survive and reply
r = call({"id": 1, "path": os.path.join(folder, "nie_ma_takiego.jpg")})
assert r["ok"] is False and "not found" in r["err"], r
bad = os.path.join(tempfile.gettempdir(), "restcull_bad.jpg")
open(bad, "wb").write(b"this is not a jpeg")
r = call({"id": 2, "path": bad})
assert r["ok"] is False, r
r = call("{broken json")
assert r["ok"] is False and r["id"] is None, r
r = call({"id": 3})  # no path
assert r["ok"] is False and r["id"] == 3, r
os.remove(bad)

ms, nf, nlm, shp, ncompo = [], 0, 0, [], 0
import time
t0 = time.perf_counter()
for i, name in enumerate(files):
    r = call({"id": 100 + i, "path": os.path.join(folder, name)})
    assert r["ok"] and r["id"] == 100 + i, r
    ms.append(r["ms"])
    for f in r["faces"]:
        nf += 1
        nlm += f["lm"]
        assert 0 <= f["box"][0] <= 1 and 0 < f["box"][2] <= 1, f
        assert f["lm"] == (f["blink"] is not None), f
        if f["lm"]:
            assert all(0 <= v <= 1 for v in f["blink"] + f["smile"]), f
        shp.append(f["sharp"])
    c = r.get("compo")
    assert (c is not None) == has_compo, r
    if c:
        ncompo += 1
        assert len(c["rules"]) == 12 and all(0 <= v <= 1 for v in c["rules"].values()), c
        assert 0 < c["score"] < 6 and all(0 <= v <= 1 for v in c["subject"]), c
        assert c["horizon"] is None or (len(c["horizon"]) == 4 and abs(c["tilt"]) <= 10), c
        assert ("m5" in c) == ready.get("m5", False), c
wall = time.perf_counter() - t0
print(json.dumps({"photos": len(files), "faces": nf, "with_landmarks": nlm, "with_compo": ncompo,
                  "ms_median": statistics.median(ms), "ms_p95": sorted(ms)[int(len(ms) * 0.95) - 1],
                  "photos_per_s_single_process": round(len(files) / wall, 1)}))
p.stdin.close()
p.wait(timeout=10)
print("exit code:", p.returncode)

