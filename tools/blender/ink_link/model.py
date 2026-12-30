"""Exports the selection as a GLB that holds nothing but the model and Ink's IDs."""

import hashlib
import json
import os
import re
import struct
import uuid

import bpy

from .pipe import InkError

KEY = "ink_id"
LARGEST = 64 * 1024 * 1024
KINDS = {"MESH", "CURVE", "SURFACE", "META", "FONT"}
_GLB, _JSON = 0x46546C67, 0x4E4F534A


def roots(context):
    """The selected objects without the ones that come along with a selected parent."""
    chosen = set(context.selected_objects)
    return [item for item in context.selected_objects if not _parents(item) & chosen]


def _parents(item):
    out = set()
    while item := item.parent:
        out.add(item)
    return out


def _family(items):
    """Objects with everything parented to them. `children_recursive` is slow in large files."""
    children = {}
    for item in bpy.data.objects:
        if item.parent:
            children.setdefault(item.parent, []).append(item)
    out, left = [], list(items)
    while left:
        item = left.pop()
        out.append(item)
        left += children.get(item, ())
    return out


def problem(context):
    """Why the selection can't be sent, or None. The panel asks each time it's drawn."""
    if context.mode != "OBJECT":
        return "Switch to Object Mode first"
    chosen = context.selected_objects
    if any(item.type in KINDS for item in chosen):
        return None
    if not any(part.type in KINDS for part in _family(roots(context))):
        return "Select an object with a surface"
    return None


def _id(thing):
    known = thing.get(KEY)
    return known if isinstance(known, str) and re.fullmatch("[0-9a-f]{32}", known) else None


def identify(context):
    """Gives the selection and its materials IDs, and returns the ID and name of the model.

    The same selection is always the same model, whichever object is active."""
    items = roots(context)
    family = _family(items)
    materials = [slot.material for part in family for slot in part.material_slots if slot.material]
    fixed = next((part for part in family if not _id(part) and not part.is_editable), None)
    if fixed:
        raise InkError(f"“{fixed.name}” is linked from another file. Make it local first.")
    _separate(bpy.data.objects, family)
    # A material from another file can still be sent. It only has no ID.
    _separate(bpy.data.materials, [item for item in materials if item.is_editable])
    main = context.active_object if context.active_object in items else items[0]
    known = sorted(_id(item) for item in items)
    if len(known) == 1:
        return known[0], main.name
    return hashlib.sha256("".join(known).encode()).hexdigest()[:32], main.name


# Undoing past a send takes the ID off the object again, so remember it while Blender is open.
_given = {}


def _separate(everything, chosen):
    """Duplicating something in Blender copies its ID, so the copy gets one of its own."""
    seen = {}
    for thing in sorted(everything, key=lambda thing: thing.session_uid):
        if known := _id(thing):
            seen.setdefault(known, thing)
    for thing in dict.fromkeys(chosen):
        known = _id(thing)
        if not known or seen[known] != thing:
            if not thing.is_editable:
                raise InkError(f"“{thing.name}” has the same ID as another one and can’t be changed")
            known = _given.get(thing.session_uid)
            if not known or known in seen:
                known = uuid.uuid4().hex
            thing[KEY] = known
            seen[known] = thing
        _given[thing.session_uid] = known


def export(context, path):
    """Writes the selection to `path`. The selection is the same afterwards."""
    before, active = list(context.selected_objects), context.active_object
    try:
        for part in _family(roots(context)):
            if part.visible_get():
                part.select_set(True)
        bpy.ops.export_scene.gltf(
            filepath=path,
            export_format="GLB",
            use_selection=True,
            export_apply=True,
            export_extras=True,
            export_animations=True,
            export_animation_mode="ACTIONS",
            export_morph=False,
            export_skins=False,
            export_cameras=False,
            export_lights=False,
        )
    except RuntimeError as error:
        raise InkError(f"Blender couldn’t export the model: {error}") from error
    finally:
        for item in context.selected_objects:
            item.select_set(False)
        for item in before:
            item.select_set(True)
        context.view_layer.objects.active = active
    strip(path)
    if os.path.getsize(path) > LARGEST:
        raise InkError("The model is larger than 64 MB. Use smaller textures or fewer details.")


def strip(path):
    """Removes custom properties other than Ink's IDs, which can hold anything."""
    with open(path, "rb") as file:
        data = file.read()
    magic, version, _ = struct.unpack_from("<III", data)
    length, kind = struct.unpack_from("<II", data, 12)
    if magic != _GLB or kind != _JSON:
        raise InkError("Blender wrote a model that Ink can’t read")
    content = json.loads(data[20 : 20 + length], object_hook=_strip)
    text = json.dumps(content, separators=(",", ":"), ensure_ascii=False).encode()
    text += b" " * (-len(text) % 4)
    rest = data[20 + length :]
    with open(path, "wb") as file:
        file.write(struct.pack("<III", magic, version, 20 + len(text) + len(rest)))
        file.write(struct.pack("<II", len(text), kind))
        file.write(text)
        file.write(rest)


def _strip(fields):
    extras = fields.pop("extras", None)
    if isinstance(extras, dict) and isinstance(extras.get(KEY), str):
        fields["extras"] = {KEY: extras[KEY]}
    return fields
