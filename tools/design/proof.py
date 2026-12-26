"""Render a saved Ink frame and compare a native capture with that exact reference."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from PIL import Image

from pixels import compare, descendants, rect


def read(path):
    return json.loads(path.read_bytes())


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(target, inspection, image):
    # Revisions are document-wide. Only invalidate the prepared frame and its dependencies.
    scoped = [target, inspection["document_id"], inspection["nodes"]]
    result = hashlib.sha256(json.dumps(scoped, sort_keys=True).encode())
    result.update(image.read_bytes())
    return result.hexdigest()


def render(build, scratch, doc, target, mode):
    spec = target["modes"][mode]
    frame = spec["frame"]
    request = dict(page_id=target["page"], node_ids=[frame], expand_instances=True,
                   include_paths=True, depth=24, limit=2000)
    command = [build / "ink-cli.exe", doc, "-p", target["page"], "-c"]
    raw = subprocess.check_output(command + [".call inspect " + json.dumps(request)], cwd=scratch, timeout=60)
    data = json.loads(raw)
    require(not data.get("truncated"), f"{frame} inspection was truncated")
    [node] = data["nodes"]
    require(node["id"] == frame and node["page_id"] == target["page"], "Unexpected frame or page")
    require(node["design"]["theme"].get("mode") == mode, f"Set the frame's mode to {mode}")
    [panel] = [n for n in descendants(node) if n["id"] == spec["panel"]]
    x, y, w, h = rect(panel, node)
    require(all(i == round(i) for i in [x, y, w, h]) and min(x, y) >= 0 and min(w, h) > 0,
            f"Place {spec['panel']} on whole pixels inside the frame")
    image = scratch / f"{mode}.png"
    image.unlink(missing_ok=True)
    subprocess.run(command + [f".export {image.name} {frame} --scale 1"], cwd=scratch,
                   stdout=subprocess.DEVNULL, check=True, timeout=60)
    with Image.open(image) as rendered:
        require(x + w <= rendered.width and y + h <= rendered.height,
                f"{spec['panel']} extends beyond {frame}")
    return data, image, digest(target, data, image)


def prepare(args, target, folder, scratch):
    source = (folder / target["file"]).resolve(strict=True)
    require(source.is_relative_to(folder) and source.suffix == ".ink", "Expected an Ink feature file")
    doc = scratch / "feature.ink"
    shutil.copyfile(source, doc)
    library = read(folder / "Ink UI.ink")
    feature = read(doc)
    require(any(link["document"] == library["id"] for link in feature["design"]["libraries"].values()),
            "Link this file to Ink UI first")
    stamps = {}
    for mode in target["modes"]:
        data, image, stamp = render(args.build, scratch, doc, target, mode)
        stamps[mode] = stamp
        if args.action == "prepare":
            write(scratch / f"{mode}.json", data)
            shutil.copyfile(image, scratch / f"{mode}.frame.png")
        else:
            # Keep the inspected source with this run, even after the next prepare.
            dest = args.proof / mode
            dest.mkdir(exist_ok=True)
            shutil.copyfile(args.reference / f"{mode}.json", dest / "inspect.json")
            shutil.copyfile(args.reference / f"{mode}.png", dest / "frame.png")
            original = digest(target, read(dest / "inspect.json"), dest / "frame.png")
            require(stamp == original == read(args.reference / "reference.json")["frames"][mode],
                    f"{mode} reference changed. Inspect the new design and prepare again")
    # Refresh a disposable copy. Changes outside these rendered frames are harmless.
    subprocess.run([args.build / "ink.exe", "--design-sync", "link", folder, doc],
                   check=True, stdout=subprocess.DEVNULL, timeout=90)
    for mode, stamp in stamps.items():
        require(stamp == render(args.build, scratch, doc, target, mode)[2],
                f"Stale {mode} instance. Review library updates in {target['file']} and prepare again")
    if args.action == "prepare":
        args.reference.mkdir(parents=True, exist_ok=True)
        for mode, spec in target["modes"].items():
            for ext in ("json", "png"):
                path = args.reference / f"{mode}.{ext}"
                (scratch / (f"{mode}.frame.png" if ext == "png" else path.name)).replace(path)
            print(f"{target['file']} / {target['page']} / {spec['frame']} / r{feature['revision']}")
            print(f"Inspect {args.reference / (mode + '.json')} and open {args.reference / (mode + '.png')}")
        write(args.reference / "reference.json", dict(target=target, frames=stamps))
    return feature["revision"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "compare"))
    parser.add_argument("manifest", type=Path)
    parser.add_argument("build", type=Path)
    parser.add_argument("reference", type=Path)
    parser.add_argument("proof", nargs="?", type=Path)
    args = parser.parse_args()
    args.build = args.build.resolve()
    target = read(args.manifest)
    require(set(target["modes"]) == {"dark", "light"}, "Supply dark and light references")
    folder = args.manifest.resolve().parent.parent
    if args.action == "compare":
        require((args.reference / "reference.json").exists(), "Prepare and inspect the design first")
        require(args.proof and (args.proof / "build.json").exists(), "Missing capture build identity")
        require(read(args.proof / "build.json") == read(args.build / "build.json"), "Capture build changed")
    args.reference.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.reference.parent) as temp:
        scratch = Path(temp).resolve()
        os.environ.update(INK_DATA_DIR=str(scratch / "data"), RUNE_DIRS_ROOT=str(scratch / "rune"))
        revision = prepare(args, target, folder, scratch)
    if args.action == "compare":
        failed = False
        for mode in target["modes"]:
            dest = args.proof / mode
            data = read(dest / "inspect.json")
            tree = read(args.proof / f"{mode}.tree.json")
            require(read(args.proof / f"{mode}.events.json") == target["modes"][mode]["events"],
                    f"Unexpected {mode} capture steps")
            result = compare(target, mode, data, dest / "frame.png", tree, args.proof)
            # Layer navigation is safe at the current revision once the scoped digest matches.
            result.update(preparedRevision=data["revision"], revision=revision, file=target["file"])
            path = dest / "report.json"
            write(path, result)
            print(f"{mode} {result['status']} — {result['unexplained']} unexplained pixels. {path}")
            for item in result["differences"][:6]:
                print(f"  {item['label']} — {item['detail']}")
            failed |= result["status"] != "pass"
        return int(failed)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Design comparison stopped — {error}")
