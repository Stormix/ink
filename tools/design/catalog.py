"""Compare the editable native-state boards with isolated 1x Rune captures."""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter
from functools import lru_cache
from math import ceil
from pathlib import Path

import numpy as np
from PIL import Image


# A key alone cannot distinguish variants or the ten "row" elements in Player.
STEPS = {
    "focus": "search-layers-focused",
    "find": "search-layers-results mini-close",
    "hover": "layer-text-hover mini-unlock mini-eye",
    "narrow": "layers-header-compact search-layers-compact panel-tab-layers-compact panel-tab-components-compact panel-tab-slides-compact",
    "page": "page-menu",
    "edit": "number-focused checkbox-off",
    "select": "select-hover",
    "export": "export-panel segments-format segments-scale segments-background action-wide",
    "prefs": "preferences segments-theme segments-motion switch-on switch-off",
    "components": "component-list",
    "slides": "slide-list",
    "history": "history-panel",
    "scripts": "script-shelf",
    "variables": "variables-table",
    "home": "home-actions",
    "homelist": "home-designs",
    "mixed": "number-mixed",
    "tight": "number-compact",
    "btnrest": "button-default",
    "btnhover": "button-hover",
    "btnpress": "button-pressed",
    "btnkey": "button-focus",
    "tip": "tooltip",
    "note": "notice",
    "unsaved": "confirm-save action-dismiss action-confirm",
    "picker": "colour-picker",
    "composer": "composer",
    "prototype": "prototype-controls",
    "fill": "inspector-fill",
    "answers": "review-answer avatar-0 avatar-1 avatar-2 avatar-3 avatar-4 avatar-5",
    "presence": "connected-agents",
    "canvas": "canvas-overlay agent-pointer",
    "pagefocus": "page-row-focus",
    "layerfocus": "layer-text-focus",
    "btndisabled": "button-disabled",
}
READY = """
mini-plus mini-more panel-tab-layers panel-tab-components panel-tab-slides
layers-header pages-header page-row-selected search-layers layer-frame layer-path
layer-group layer-text layer-frame-selected layers-panel number-default select-field
fill-swatch paint-row align-tools action-small checkbox-on tab-strip toolbar zoom-bar
inspector-position inspector-appearance
"""
SPECIMEN = {
    "page-row": "Page 2", "page-row-hover": "Page 3",
    "layer-rect": "Background", "layer-ellipse": "Play", "layer-image": "Artwork",
    "layer-component": "Transport", "layer-instance": "Pause",
    "layer-text-hidden": "Duration", "layer-text-locked": "Time",
}
STEPS["rows"] = " ".join(SPECIMEN)

CASES = {name: tag for tag, names in {"": READY, **STEPS}.items() for name in names.split()}
ROWS = {
    "layer-frame": "player", "layer-path": "favorite", "layer-group": "controls",
    "layer-text-focus": "focus", "layer-text": "artist", "layer-frame-selected": "cover", "layer-text-hover": "title",
}
SOLID = "Color(Spot { stack: Fill, index: 0 }, Solid)"
KEYS = {
    "number-default": "field/width", "number-focused": "field/width",
    "number-mixed": "field/width", "number-compact": "field/width",
    "select-field": "layer-blend/value", "select-hover": "layer-blend/value",
    "fill-swatch": "swatch/" + SOLID, "paint-row": "line/Spot { stack: Fill, index: 0 }",
    "colour-picker": "color/" + SOLID + "-content", "page-row-selected": "page/page-1",
    "switch-off": "switch/Compact inspector", "switch-on": "switch/Momentum",
    "page-row-focus": "page/page-4",
    "page-menu": "page-menu-menu", "preferences": "preferences-dialog", "home-actions": "home-open",
}
ROWS.update({"layer-rect": "rect", "layer-ellipse": "ellipse", "layer-image": "image",
             "layer-component": "component", "layer-instance": "instance",
             "layer-text-hidden": "hidden", "layer-text-locked": "locked"})
KEYS.update({"page-row": "page/page-2", "page-row-hover": "page/page-3"})

PADDING = {"search-layers-focused": 1, "search-layers-results": 1, "number-focused": 1, "button-focus": 4}


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def export(cli, states, components, mode, page, out):
    if any(not re.fullmatch(r"[a-z0-9-]+", name) for name in components):
        raise ValueError("Invalid component ID")
    lines = [f".export {name}/design.png {mode}-{name} --scale 1" for name in components]
    for name in components:
        (out / name).mkdir()
    run = subprocess.run([cli, states, "-p", page], cwd=out, timeout=120,
                         encoding="utf-8", input="\n".join(lines) + "\n", capture_output=True)
    if run.returncode:
        raise RuntimeError(run.stderr or run.stdout)


def target(name, key, tree, mode):
    elements = tree["elements"]

    def one(items, description):
        if len(items) != 1:
            raise ValueError(f"{len(items)} candidates for {description}")
        return items[0]

    def by_key(key):
        return one([e for e in elements if e.get("key") == key], key)

    def within(node, child):
        return one([e for e in elements if e["path"].startswith(node["path"] + "/")
                    and e.get("key") == child], child)

    def below(node):
        return [e for e in elements if e["path"].startswith(node["path"] + "/")]

    if name.startswith("avatar-") or name == "review-answer":
        index = 0 if name == "review-answer" else int(name.split("-")[1])
        review = by_key(f"review/example-{index}")
        if not any(e.get("text") == "Ready to review" for e in below(review)):
            raise ValueError("No outstanding reply")
        if name == "review-answer":
            return review
        details = below(within(review, "details"))
        label = one([e for e in details if e.get("text") == "VNJTLS"[index]], name)
        return one([e for e in details if e["path"] == label["path"].rsplit("/", 1)[0]], name)
    if name == "connected-agents":
        people = by_key("connected-agents")
        rows = [e for e in below(people) if e.get("key", "").startswith("person/")]
        if len(rows) != 2 or not {"Vale", "Noa"} <= {e.get("text") for e in below(people)}:
            raise ValueError("Expected Vale and Noa on the private pipe")
        return people
    if name in ("agent-pointer", "canvas-overlay"):
        pointer = one([e for e in elements if e.get("key", "").startswith("pointer/")
                       and any(label.get("text") == "Noa" for label in below(e))], "Noa's pointer")
        if name == "canvas-overlay":
            measure = by_key("measure")
            if (by_key("field/name").get("text") != "Cover"
                    or not any(e.get("text") == "314 × 314" for e in below(measure))):
                raise ValueError("Expected the selected 314 × 314 Cover")
            # Include the handles, both selection outlines, the size tag and Noa's pointer.
            x, y = measure["rect"][:2]
            return {**by_key(key), "rect": [x - 93, y - 337, 346, 356]}
        # Rune positions this overlay via zero-sized containers. Crop the visible children.
        boxes = [e["rect"] for e in below(pointer) if min(e["rect"][2:]) > 0]
        x, y = min(b[0] for b in boxes), min(b[1] for b in boxes)
        return {**pointer, "rect": [x, y, max(b[0] + b[2] for b in boxes) - x,
                                    max(b[1] + b[3] for b in boxes) - y]}
    if name == "composer":
        composer = by_key(key)
        if not any(e.get("text") == "Give the title more room above the player." for e in below(composer)):
            raise ValueError("Expected the unsent draft")
        return composer
    if name == "prototype-controls":
        section = by_key(key)
        if not any(e.get("text") == "On click" for e in below(section)):
            raise ValueError("Prototype is collapsed")
        return section
    if name == "tooltip":
        tip = tree.get("tooltip") or {}
        if tip.get("text") != "Frame F" or not by_key("tool-frame").get("hover"):
            raise ValueError("Frame help is not visible")
        # Rune paints tooltips outside the element tree.
        return {"path": "tooltip", "rect": tip["rect"], "opacity": 1}
    if name in ("confirm-save", "action-dismiss", "action-confirm"):
        dialog = by_key("confirm-dialog")
        if dialog.get("label") != "Save changes to Player?":
            raise ValueError("Expected the unsaved Player dialog")
        if name == "confirm-save":
            return dialog
        label = "Cancel" if name == "action-dismiss" else "Save"
        return one([e for e in elements if e["path"].startswith(dialog["path"] + "/")
                    and e["role"] == "button" and e.get("label") == label], label)
    if name.startswith("button-"):
        button = by_key("make-component")
        if button.get("disabled") and button["focusable"]:
            raise ValueError("Disabled Create component must not be a tab stop")
        state = ("disabled" if button.get("disabled") else "pressed" if button.get("press") else "hover" if button.get("hover")
                 else "focus" if button["focusVisible"] else "default")
        if name != "button-" + state or button.get("label") != "Create component":
            raise ValueError(f"Unexpected Create component state {state}")
        return button
    if name in ("page-row-focus", "layer-text-focus"):
        node = within(by_key("layer/focus"), key) if name in ROWS else by_key(KEYS[name])
        label = "Track" if name in ROWS else "Page 4"
        if node["label"] != label or not (node["focused"] and node["focusVisible"]):
            raise ValueError(f"{label} lacks keyboard focus")
        return node
    if name in SPECIMEN:
        node = within(by_key("layer/" + ROWS[name]), key) if name in ROWS else by_key(KEYS[name])
        if node["label"] != SPECIMEN[name] or bool(node.get("hover")) != (name == "page-row-hover"):
            raise ValueError("Unexpected specimen row or hover state")
        if name == "layer-text-hidden" and within(node, "eye")["label"] != "Show":
            raise ValueError("Layer is visible")
        if name == "layer-text-locked" and within(node, "lock")["label"] != "Unlock":
            raise ValueError("Layer is unlocked")
        return node
    if name in ROWS:
        row = within(by_key("layer/" + ROWS[name]), key)
        if (bool(row.get("itemSelected")) != (name == "layer-frame-selected")
                or bool(row.get("hover")) != (name == "layer-text-hover")):
            raise ValueError("Unexpected layer selection or hover")
        return row
    node = by_key(KEYS.get(name, key))
    if name == "page-row-selected" and not node.get("itemSelected"):
        raise ValueError("Page 1 is not selected")
    if name.startswith("select-") and bool(node.get("hover")) != (name == "select-hover"):
        raise ValueError("Wrong dropdown hover state")
    if name.startswith("segments-"):
        expected = {"segments-format": "PNG", "segments-scale": "1×", "segments-background": "None",
                    "segments-theme": mode.title(), "segments-motion": "System"}
        selected = [e.get("label") for e in elements
                    if e["path"].startswith(node["path"] + "/") and e.get("itemSelected")]
        if selected != [expected[name]]:
            raise ValueError(f"Unexpected selection {selected}")
    if name.startswith("switch-"):
        control = within(node, "control")
        if (within(control, "thumb")["rect"][0] > control["rect"][0] + 1) != (name == "switch-on"):
            raise ValueError("Wrong switch state")
        return control
    if name.startswith("layers-header"):
        node = by_key("toggle-layers")
    elif name == "pages-header":
        node = by_key("page-new")
    elif name.startswith(("number-", "search-layers")):
        focused = name.endswith(("-focused", "-results"))
        expected = "314" if name.startswith("number-") else "Cover" if name.endswith("-results") else ""
        if name == "number-mixed":
            expected = ""
            stack = [tree["accessibility"]]
            while stack:
                item = stack.pop()
                if item.get("key") == node["key"] and item.get("placeholder") == "Mixed":
                    break
                stack.extend(item.get("children", []))
            else:
                raise ValueError("Width does not show the Mixed placeholder")
        if name == "number-compact" and by_key("scrub/width")["rect"][2] != 26:
            raise ValueError("Width is not in the compact layout")
        if node["focused"] != focused or node["text"] != expected:
            raise ValueError("Text or focus differs from the requested state")
    elif name.startswith("checkbox-"):
        if (within(node, "mark")["opacity"] > 0) != (name == "checkbox-on"):
            raise ValueError("Checkbox state differs")
    elif name != "home-actions":
        return node
    return one([e for e in elements if e["path"] == node["path"].rsplit("/", 1)[0]], "parent")


@lru_cache(maxsize=3)
def capture(proof, tag):
    tree = read(proof / f"{tag}.tree.json")
    if tree["title"] != "Ink" or not tree["settle"]["ready"] or tree["settle"]["timedOut"]:
        raise ValueError(f"{tag} is not a settled Ink capture")
    with Image.open(proof / f"{tag}.png") as image:
        if tree["scale"] != 1 or list(image.size) != tree["viewport"]:
            raise ValueError(f"{tag} needs a 1x capture matching its tree")
        return tree, image.convert("RGB")


def measure(name, component, mode, proof, colors, out, frame, review, master):
    key = component["capture"]
    if name not in CASES and "Tool" not in component["state"]:
        raise ValueError(f"No native replay for {name}")
    step = CASES.get(name)
    tag = f"{mode}-{step}" if step else mode
    tree, image = capture(proof, tag)
    expected = [1280, 1760 if step == "answers" else 820]
    if tree["viewport"] != expected:
        raise ValueError(f"{tag} needs {expected}")
    elements = tree["elements"]
    if not any(e.get("key") == "workspace" and e["fill"].upper() == colors["ink/canvas"] for e in elements):
        raise ValueError("Workspace color differs from the library mode")
    node = target(name, key, tree, mode)
    if name == "button-disabled":
        if (frame.get("master") != "ui.button-disabled" or frame["opacity"] != 1
                or any("opacity" in override for override in frame["overrides"].values())):
            raise ValueError("Use the linked disabled button without opacity overrides")
        if node.get("layerOpacity") != master["opacity"]:
            raise ValueError(f"Expected disabled opacity {master['opacity']}, got {node.get('layerOpacity')}")
    if name.startswith("avatar-") and node["fill"].upper() != colors["ink/presence/" + name.split("-")[1]]:
        raise ValueError("Wrong avatar color")
    x, y, w, h = node["rect"]
    pad = PADDING.get(name, 0)
    if abs(frame["width"] - w) >= .1 or abs(frame["height"] - h) >= .1:
        raise ValueError(f"Expected {frame['width']} × {frame['height']}, got {w} × {h}")
    parents = [e for e in elements if node["path"].startswith(e["path"] + "/")]
    for parent in parents:
        if parent.get("clips"):
            a, b, width, height = parent["rect"]
            if x-pad < a or y-pad < b or x+w+pad > a+width or y+h+pad > b+height:
                raise ValueError("Clipped by " + parent["path"])
    left, top = round(x)-pad, round(y)-pad
    right, bottom = left+ceil(w)+2*pad, top+ceil(h)+2*pad
    if (w <= 0 or h <= 0 or left < 0 or top < 0 or right > image.width or bottom > image.height
            or any(not e["opacity"] or not e.get("layerOpacity", 1) for e in [node, *parents])):
        raise ValueError("Outside viewport or invisible")
    crop = image.crop((left, top, right, bottom))
    crop.save(out / "app.png")
    with Image.open(out / "design.png") as design:
        if design.size != crop.size or design.convert("RGBA").getchannel("A").getextrema()[0] != 255:
            raise ValueError(f"Expected a fully painted {crop.size} frame")
        delta = np.asarray(crop, dtype="<i2") - np.asarray(design.convert("RGB"), dtype="<i2")
    raw = np.abs(delta).astype(np.uint8)
    changed = raw.max(axis=2)
    Image.fromarray(raw).save(out / "raw.png")
    heat = np.zeros((*changed.shape, 4), dtype=np.uint8)
    heat[changed > 0] = [255, 67, 59, 160]
    Image.fromarray(heat).save(out / "diff.png")
    # Keep every signed channel difference. Any change to the reviewed raster, even
    # one shifted pixel with the same magnitude, needs another visual inspection.
    fingerprint = hashlib.sha256(delta.tobytes()).hexdigest()
    bounds = [round(v, 2) for v in node["rect"]]
    errors = []
    if review.get("rect") != bounds:
        errors.append(dict(label="Position or size", detail=f"Reviewed {review.get('rect')}, found {bounds}"))
    if changed.any() and review.get(mode) != fingerprint:
        errors.append(dict(label="Changed pixels", detail="Inspect the new difference map at 1×."))
    return dict(capture=tag, path=node["path"], rect=bounds, bounds=[left, top, crop.width, crop.height],
                differentPixels=int(np.count_nonzero(changed)), pixels=crop.width * crop.height,
                maxChannelDelta=int(changed.max()), deltaSha256=fingerprint, differences=errors)


def verify_link(cli, folder, library, states):
    link = states["design"]["libraries"]["ui"]
    if (link["document"] != library["id"] or link["revision"] != library["revision"]
            or link["source"] != "Ink UI.ink"):
        raise ValueError("Refresh the Ink UI link in Native states.ink")
    target = folder / "Native states.ink"
    subprocess.run([cli.with_name("ink.exe"), "--design-sync", "link", folder, target],
                   check=True, stdout=subprocess.DEVNULL, timeout=90)
    if states != read(target):
        raise ValueError("Stale library content in Native states.ink")


def compare_boards(proof, cli, folder, out):
    library = read(folder / "Ink UI.ink")
    source = folder / "Native states.ink"
    doc = read(source)
    components = read(folder / "components.json")["components"]
    reviewed = read(folder / "catalog-review.json")
    if set(components) != {name for name, node in library["nodes"].items() if node.get("component")}:
        raise ValueError("Library masters and components.json disagree")
    if not components or reviewed["document"] != doc["id"]:
        raise ValueError("Wrong native reference document")
    verify_link(cli, folder, library, doc)
    pages = {}
    for root in doc["roots"]:
        stack = [root]
        while stack:
            layer = stack.pop()
            if layer in pages:
                raise ValueError(f"Duplicate layer {layer}")
            pages[layer] = doc["nodes"][root]["page_id"]
            stack.extend(doc["nodes"][layer]["children"])
    report = {"document": doc["id"], "revision": doc["revision"], "libraryRevision": library["revision"],
              "proof": str(proof.resolve()), "build": read(proof / "build.json")["Build"], "modes": {}}
    failed = False
    for mode, page in (("dark", "page-1"), ("light", "light")):
        colors = {}
        for key in ["ink/canvas", *(f"ink/presence/{i}" for i in range(6))]:
            values = library["design"]["variables"][key]["values"]
            value = next(e["value"] for e in reversed(values) if e["theme"].get("mode", mode) == mode)
            colors[key] = value.upper() + "FF"
        dest = out / mode
        dest.mkdir()
        export(cli, source, components, mode, page, dest)
        rows = {}
        for name, component in components.items():
            frame_id = f"{mode}-{name}"
            row = dict(document=doc["id"], file=source.name, page=page, frame=frame_id,
                       revision=doc["revision"], theme=mode, state=component["state"], captureKey=component["capture"])
            try:
                frame = doc["nodes"][frame_id]
                if (pages[frame_id] != page or frame["kind"] != "frame"
                        or frame["design"]["theme"]["mode"] != mode):
                    raise ValueError("Wrong reference frame, page or mode")
                art = doc["nodes"][frame["children"][-1]]
                review = reviewed["components"].get(name, {})
                row.update(measure(name, component, mode, proof, colors, dest / name, art, review,
                                   library["nodes"][name]))
            except (OSError, KeyError, ValueError, IndexError) as error:
                row["differences"] = [dict(label="Missing comparison", detail=str(error))]
            row["status"] = "fail" if row["differences"] else "pass"
            if row["differences"]:
                failed = True
                print(frame_id, row["differences"][0]["detail"])
                for diff in row["differences"]:
                    diff["node"] = frame_id
            (dest / name / "report.json").write_text(json.dumps(row, indent=2) + "\n", encoding="utf-8")
            rows[name] = row
        counts = Counter(row["status"] for row in rows.values())
        report["modes"][mode] = {"counts": counts, "components": rows}
        print(mode, dict(counts))
    (out / "coverage.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return int(failed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("proof", type=Path, help="verify-ink proof directory with both themes")
    parser.add_argument("cli", type=Path, help="ink-cli from the matching build")
    parser.add_argument("--library", type=Path, default=Path("design/Ink UI.ink"))
    parser.add_argument("--out", type=Path, help="new directory, defaults to <proof>/catalog")
    args = parser.parse_args()
    out = args.out or args.proof / "catalog"
    out.mkdir()
    with tempfile.TemporaryDirectory(dir=out) as temp:
        folder = Path(temp).resolve()
        for filename in ("Ink UI.ink", "Native states.ink", "components.json", "catalog-review.json"):
            shutil.copyfile(args.library.with_name(filename), folder / filename)
        return compare_boards(args.proof, args.cli.resolve(), folder, out)


if __name__ == "__main__":
    sys.exit(main())
