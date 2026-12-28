"""Compare Rune geometry and paint with an expanded Ink subtree at 1x."""
from math import ceil, floor

import numpy as np
from PIL import Image


def descendants(node):
    yield {**node, **node.get("resolved", {})}
    for child in node.get("children", []):
        yield from descendants(child)


def rect(node, frame):
    b = node["bounds"]
    return [b["x"] - frame["bounds"]["x"], b["y"] - frame["bounds"]["y"], b["width"], b["height"]]


def close(a, b):
    return len(a) == len(b) and all(abs(x - y) < 0.1 for x, y in zip(a, b))


def color(value):
    return value.upper() + ("FF" if len(value) == 7 else "")


def coverage(picture, area):
    region = np.asarray(picture, dtype=np.int16)[area][:, :, :3]
    bg = np.median(region.reshape(-1, 3), axis=0)
    return np.abs(region - bg).max(axis=2)


def same_icon(a, b):
    # Compare the inked shape, independent of how each engine samples a diagonal.
    # A translated glyph changes its centroid even when both boxes are identical.
    if not a.sum() or not b.sum():
        return False
    axes = np.indices(a.shape)
    center_a = (axes * a).sum(axis=(1, 2)) / a.sum()
    center_b = (axes * b).sum(axis=(1, 2)) / b.sum()
    return np.max(np.abs(center_a - center_b)) < .25 and np.abs(a - b).sum() < .2 * (a + b).sum()


def compare(target, mode, inspection, frame_png, tree, proof):
    config = target["modes"][mode]
    [frame] = inspection["nodes"]
    [panel] = [n for n in descendants(frame) if n["id"] == config["panel"]]
    nodes = list(descendants(panel))
    root = [e for e in tree["elements"] if e.get("key") == target["key"]]
    if len(root) != 1:
        raise ValueError(f"Expected one Rune element named {target['key']}, got {len(root)}")
    root = root[0]
    elements = [e for e in tree["elements"] if e["path"].startswith(root["path"] + "/")]
    x, y, w, h = map(round, rect(panel, frame))
    crop = x, y, x + w, y + h
    out = proof / mode
    out.mkdir(exist_ok=True)
    with Image.open(proof / f"{mode}.png") as capture:
        if list(capture.size) != target["viewport"] or crop[2] > capture.width or crop[3] > capture.height:
            raise ValueError("Wrong screenshot size or cropped panel")
        app = capture.convert("RGBA").crop(crop)
    with Image.open(frame_png) as image:
        design = image.convert("RGBA").crop(crop)
    design.save(out / "design.png")
    app.save(out / "app.png")
    delta = np.abs(np.asarray(design, dtype=np.int16) - np.asarray(app)).max(axis=2)
    raw = delta > 0
    edge = np.zeros_like(raw)
    shadow = np.zeros_like(raw)
    glyph = np.zeros_like(raw)
    rounding = np.zeros_like(raw)
    errors = []

    def fail(label, detail):
        errors.append(dict(label=label, detail=detail, node=panel["id"]))

    if tree["viewport"] != target["viewport"] or tree["scale"] != 1 or not tree["settle"]["ready"] or tree["settle"]["timedOut"]:
        fail("Capture", "Expected a settled view at the requested size and 1× scale")

    def box(bounds, pad=0):
        ax, ay, width, height = bounds
        return (slice(max(0, floor(ay - y) - pad), max(0, ceil(ay + height - y) + pad)),
                slice(max(0, floor(ax - x) - pad), max(0, ceil(ax + width - x) + pad)))

    def check_shape(name, node, element):
        bounds = rect(node, frame)
        if not close(bounds, element["rect"]):
            fail(name, f"Expected bounds {bounds}, found {element['rect']}")
        if "stroke" in node and color(node["stroke"]["color"]) != color(element.get("borderColor", "")):
            fail(name, "Border color differs")
        if "shadow" in node:
            elevation = node["shadow"]
            native = element.get("shadows", [])
            if (len(native) != 1 or color(elevation["color"]) != color(native[0]["color"])
                    or any(elevation[k] != native[0][k] for k in ("x", "y", "blur", "spread"))):
                fail(name, "Elevation differs")
        radius = node.get("radius", 0)
        if "radius" in node and abs(element["radius"] - radius) >= .1:
            fail(name, f"Expected radius {radius}, found {element['radius']}")
        fill = color(node.get("fill", {}).get("color", "#00000000"))
        if fill != color(element["fill"]):
            fail(name, f"Expected fill {fill}, found {element['fill']}")
        elif fill[-2:] not in ("00", "FF"):
            rounding[box(bounds)] = delta[box(bounds)] <= 1
        if radius and fill[-2:] != "00":
            # The two rasterizers cover the circular edges differently.
            left, top, width, height = bounds
            for cx in (left + radius, left + width - radius):
                for cy in (top + radius, top + height - radius):
                    iy, ix = np.ogrid[:h, :w]
                    dx, dy = ix + x + .5 - cx, iy + y + .5 - cy
                    quadrant = (dx * (cx - left - width / 2) >= 0) & (dy * (cy - top - height / 2) >= 0)
                    distance = np.hypot(dx, dy)
                    edge[:] |= quadrant & (distance >= radius - 2) & (distance <= radius + 1)
                    if node is panel and "shadow" in node:
                        # The Ink exporter paints a shadow beyond the clipped native panel.
                        shadow[:] |= quadrant & (distance > radius + 1) & (delta <= 12)

    check_shape(target["key"], panel, root)
    for name, anchor in config.get("anchors", target.get("anchors", {})).items():
        matches = [n for n in nodes if n["id"].split("/")[-1] == name]
        found = [e for e in elements if e.get("key") == anchor or e["path"].endswith("/" + anchor)]
        if not found and "/" in anchor:
            parent, child = anchor.rsplit("/", 1)
            paths = [e["path"] + "/" + child for e in elements if e.get("key") == parent]
            found = [e for e in elements if e["path"] in paths]
        if len(matches) != 1 or len(found) != 1:
            fail(name, f"Need one design layer and one Rune element for {anchor}")
        else:
            check_shape(name, matches[0], found[0])

    # Text and icons are shaped by different rasterizers. Restrict allowances to
    # matched glyph runs, with the same metrics, paint and nonempty foreground.
    runs = [e for e in elements if e["role"] in ("text", "icon", "textbox")]
    matched = 0
    for node in nodes:
        text = node["kind"] == "text"
        group = node["id"].split("/")[-1] in target.get("glyphGroups", [])
        if not text and not group and node["kind"] != "path":
            continue
        name = node["text"] if text else node["name"]
        bounds = rect(node, frame)
        match = next((e for e in runs if (
            e["role"] in ("text", "textbox") and (e.get("text") or e.get("label")) == name
            and close(bounds[:2], e["rect"][:2]) and abs(bounds[3] - e["rect"][3]) < .1
            if text else e["role"] == "icon" and close(bounds, e["rect"]))), None)
        if match is None:
            fail(name, f"No matching Rune glyph at {bounds[:2]}")
            continue
        runs.remove(match)
        matched += 1
        if text:
            style, typo = match["textStyle"], node["typography"]
            expected = [node["font_size"], node.get("font_weight", 400), node["font_size"] * typo["line_height"],
                        typo["letter_spacing"]]
            actual = [style[k] for k in ("size", "weight", "lineHeight", "tracking")]
            if (not close(expected, actual) or style["family"] != node["font_family"]
                    or style["italic"] != typo["italic"]):
                fail(name, f"Expected {node['font_family']} {expected}, found {style}")
            ink = match.get("inkBounds", match["rect"]).copy()
            if match["role"] == "textbox" and not match.get("text"):
                # Rune exposes the placeholder label, but only measures entered text.
                ink[2] = min(ink[2], ceil(len(name) * node["font_size"] * .52))
            else:
                ink[2] = min(ink[2], match["textSize"][0])
                if color(node["fill"]["color"]) != color(match["color"]):
                    fail(name, "Text color differs")
        else:
            ink = match["rect"]
            strokes = [c["fill"] for c in node["children"]] if group else [node.get("stroke") or node["fill"]]
            if any(color(s["color"]) != color(match["color"]) for s in strokes):
                fail(name, "Icon color differs")
        area = box(ink, 1 if text else 0)
        a, b = coverage(design, area), coverage(app, area)
        if not text and not same_icon(a, b):
            fail(name, "Icon shape or position differs")
        if text and (not a.sum() or min(a.sum(), b.sum()) < max(a.sum(), b.sum()) * .68):
            fail(name, "Glyph coverage differs")
        glyph[area] = True
    if runs:
        fail("Unexpected content", ", ".join(e["path"].split("/")[-1] for e in runs)[:500])
    remaining = raw & ~(rounding | edge | glyph | shadow)
    if remaining.any():
        ry, rx = np.nonzero(remaining)
        fail("Unexplained pixels", f"{len(rx)} pixels, first at ({x + rx[0]}, {y + ry[0]})")
    heat = np.zeros((h, w, 4), dtype=np.uint8)
    heat[raw] = [255, 67, 59, 160]
    heat[remaining] = [255, 0, 0, 255]
    Image.fromarray(heat).save(out / "diff.png")
    Image.fromarray(delta.astype(np.uint8)).save(out / "raw.png")
    return dict(document=inspection["document_id"], page=target["page"], frame=frame["id"],
                revision=inspection["revision"], theme=mode, state=target["state"], bounds=[x, y, w, h],
                status="fail" if errors else "pass", differences=errors, raw=int(raw.sum()),
                unexplained=int(remaining.sum()), matchedRuns=matched,
                exceptions=dict(alphaRounding=int((raw & rounding).sum()),
                                exteriorShadow=int((raw & shadow).sum()),
                                roundedEdges=int((raw & edge & ~rounding).sum()),
                                glyphRasterization=int((raw & glyph & ~edge & ~rounding).sum())))
