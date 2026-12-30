"""Sends the selected objects to a design that is open in Ink."""

import os
import queue
import threading
import uuid

import bpy

from . import model, pipe
from .pipe import InkError

PROTOCOL = 1


class Link:
    """The design this Blender window sends to. It is never saved in the file."""

    address = token = folder = document = None
    busy = None
    message = ""
    failed = False


_done = queue.SimpleQueue()


def _start(busy, work, done):
    """Runs `work` on a thread and `done` with its result on Blender's main thread."""
    answers = _done
    Link.busy, Link.message, Link.failed = busy, "", False

    def run():
        try:
            answers.put((done, work(), None))
        except InkError as error:
            answers.put((done, None, str(error)))
        except Exception as error:
            answers.put((done, None, f"Something went wrong: {error}"))

    threading.Thread(target=run, daemon=True).start()
    if not bpy.app.timers.is_registered(_poll):
        # Opening a file would drop the timer, and Ink’s answer with it.
        bpy.app.timers.register(_poll, first_interval=0.1, persistent=True)


def _poll():
    try:
        done, result, error = _done.get_nowait()
    except queue.Empty:
        return 0.1 if Link.busy else None
    Link.busy = None
    if error:
        Link.message, Link.failed = error, True
    else:
        done(result)
    for window in bpy.context.window_manager.windows:
        for area in window.screen.areas:
            if area.type == "VIEW_3D":
                area.tag_redraw()
    return None


def _group():
    return os.environ.get("INK_BLENDER_GROUP") or "ink"


def _pair(file):
    found = pipe.windows(_group())
    if not found:
        raise InkError("Open a design in Ink first")
    if len(found) > 1:
        raise InkError("Several Ink windows are open. Keep one open to connect.")
    request = {"method": "pair", "protocol": PROTOCOL, "file": file}
    return found[0], pipe.ask(found[0], request)


def _paired(result):
    Link.address, answer = result
    Link.token, Link.folder = answer["token"], answer["folder"]
    Link.document = answer["document"]


def _forget():
    Link.address = Link.token = Link.folder = Link.document = None


class INK_OT_connect(bpy.types.Operator):
    bl_idname = "ink.connect"
    bl_label = "Connect to Ink"
    bl_description = "Ask Ink to accept models from this file into the design in front"

    @classmethod
    def poll(cls, context):
        return not Link.busy

    def execute(self, context):
        file = os.path.basename(bpy.data.filepath) or "Unsaved file"
        _start("Answer in Ink", lambda: _pair(file), _paired)
        return {"FINISHED"}


class INK_OT_disconnect(bpy.types.Operator):
    bl_idname = "ink.disconnect"
    bl_label = "Disconnect"
    bl_description = "Stop sending to this design. Models that are there stay"

    @classmethod
    def poll(cls, context):
        return not Link.busy

    def execute(self, context):
        _forget()
        Link.message = ""
        return {"FINISHED"}


class INK_OT_send(bpy.types.Operator):
    bl_idname = "ink.send"
    bl_label = "Send to Ink"
    bl_description = (
        "Place the selected objects in the design, or update them there. "
        "Adds an ID to the objects and their materials so Ink can recognize them"
    )
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        if Link.busy or not Link.token:
            return False
        if problem := model.problem(context):
            cls.poll_message_set(problem)
            return False
        return True

    def execute(self, context):
        transfer = uuid.uuid4().hex
        path = os.path.join(Link.folder, f"{transfer}.glb")
        try:
            if not os.path.isdir(Link.folder):
                _forget()
                raise InkError("Ink was closed. Connect again.")
            source, name = model.identify(context)
            model.export(context, path)
        except (InkError, OSError) as error:
            if os.path.exists(path):
                os.remove(path)
            Link.message, Link.failed = str(error), True
            self.report({"ERROR"}, str(error))
            return {"CANCELLED"}
        address = Link.address
        request = {
            "method": "send",
            "token": Link.token,
            "transfer": transfer,
            "source": source,
            "name": name,
        }

        def work():
            try:
                return pipe.ask(address, request)
            finally:
                if os.path.exists(path):
                    os.remove(path)

        def sent(answer):
            Link.message = f"{'Placed' if answer['placed'] else 'Updated'} {name}"

        _start(f"Sending {name}", work, sent)
        return {"FINISHED"}


class INK_PT_link(bpy.types.Panel):
    bl_label = "Ink"
    bl_idname = "INK_PT_link"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Ink"

    def draw(self, context):
        layout = self.layout
        if Link.token:
            row = layout.row()
            row.label(text=Link.document, icon="LINKED")
            row.operator("ink.disconnect", text="", icon="X")
            layout.operator("ink.send", icon="EXPORT")
        else:
            layout.operator("ink.connect", icon="LINKED")
        if text := Link.busy or Link.message:
            icon = "ERROR" if Link.failed and not Link.busy else "INFO"
            layout.label(text=text, icon=icon)


CLASSES = (INK_OT_connect, INK_OT_disconnect, INK_OT_send, INK_PT_link)


def register():
    for item in CLASSES:
        bpy.utils.register_class(item)


def unregister():
    global _done
    if bpy.app.timers.is_registered(_poll):
        bpy.app.timers.unregister(_poll)
    for item in reversed(CLASSES):
        bpy.utils.unregister_class(item)
    _forget()
    Link.busy, _done = None, queue.SimpleQueue()
