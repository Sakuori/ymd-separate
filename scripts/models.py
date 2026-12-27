#!/usr/bin/env python3
"""The models of ymd-separate.

  models.py get                 leaves them in ./models, from the release of this repository
  models.py pack <converter>    makes them from what their authors publish, in ./dist

Both refuse any file that isn't the one in models.lock.json. `pack` needs requirements.txt, and
the folder `scripts` of BSRoformer.cpp, which `engine/build.sh sources` gets.
"""

import hashlib
import json
import pathlib
import sys
import tempfile
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCK = json.loads((ROOT / "models.lock.json").read_text())
RELEASE = "https://github.com/galexbh/ymd-separate/releases/download/models-1"


def is_the_one(file, sha256):
    digest = hashlib.sha256()
    with file.open("rb") as body:
        while block := body.read(1 << 20):
            digest.update(block)
    return digest.hexdigest() == sha256


def fetch(url, file, sha256):
    request = urllib.request.Request(url, headers={"User-Agent": "ymd-separate"})
    with urllib.request.urlopen(request, timeout=120) as answer, file.open("wb") as out:
        while block := answer.read(1 << 20):
            out.write(block)
    if not is_the_one(file, sha256):
        file.unlink()
        sys.exit(f"{url} is not the file in models.lock.json")


def get():
    folder = ROOT / "models"
    folder.mkdir(exist_ok=True)
    for name, model in LOCK.items():
        file = folder / name
        if not (file.is_file() and is_the_one(file, model["sha256"])):
            fetch(f"{RELEASE}/{name}", file, model["sha256"])


def convert(checkpoint, file, converter):
    """From the format of PyTorch, that can run code when it is opened. Here only data is read."""
    import torch

    weights = torch.load(checkpoint, map_location="cpu", weights_only=True)
    # In an order that doesn't depend on the file they come in.
    weights = dict(sorted(weights.items()))
    sys.path.insert(0, converter)
    import convert_to_gguf

    # The converter would open the file again, and without that.
    convert_to_gguf.torch.load = lambda *_, **__: weights
    config = str(ROOT / "scripts" / "kim.yaml")
    convert_to_gguf.convert(str(checkpoint), str(file), config, dtype="q8_0", name="kim")


def pack(converter):
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    for name, model in LOCK.items():
        source, file = model["source"], dist / name
        if source["sha256"] == model["sha256"]:
            fetch(source["url"], file, source["sha256"])
        else:
            with tempfile.TemporaryDirectory() as folder:
                checkpoint = pathlib.Path(folder) / "model.ckpt"
                fetch(source["url"], checkpoint, source["sha256"])
                convert(checkpoint, file, converter)
        if not is_the_one(file, model["sha256"]) or file.stat().st_size != model["size"]:
            sys.exit(f"{name} came out different from the one in models.lock.json")
        print(name, "is the one in models.lock.json")
    (dist / "LICENSES.md").write_bytes((ROOT / "licenses" / "models.md").read_bytes())


match sys.argv[1:]:
    case ["get"]:
        get()
    case ["pack", converter]:
        pack(converter)
    case _:
        sys.exit(__doc__)
