"""Fallback RAW decoder for Restcull (LibRaw via rawpy).

Restcull normally takes the ready-made JPEG preview embedded in the RAW file. This script is used only when
there is no preview or it is too small for face analysis. It saves the decoded image (rotated, max 2048 px)
as a JPEG. The original is only read.

Protocol: argument 1 = output directory; stdin = lines `id<TAB>path`; stdout = `id ok` or `id err description`.
"""
import os
import sys

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")

import rawpy
from PIL import Image

LONG = 2048


def decode(path, out_path):
    with rawpy.imread(path) as raw:
        long_side = max(raw.sizes.width, raw.sizes.height)
        # decode big sensors at half resolution (several times faster, and we shrink to 2048 px anyway)
        rgb = raw.postprocess(half_size=long_side > 2600, use_camera_wb=True, output_bps=8)
    img = Image.fromarray(rgb)
    img.thumbnail((LONG, LONG))
    tmp = out_path + ".tmp"
    img.save(tmp, format="JPEG", quality=90)
    os.replace(tmp, out_path)


def main():
    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    for line in sys.stdin:
        line = line.rstrip("\r\n")
        if not line:
            continue
        pid, _, path = line.partition("\t")
        try:
            decode(path, os.path.join(out_dir, pid + ".jpg"))
            print(pid, "ok", flush=True)
        except BaseException as e:  # noqa: BLE001 - one bad file must not stop the rest
            print(pid, "err", str(e).replace("\n", " ")[:200], flush=True)


if __name__ == "__main__":
    main()
