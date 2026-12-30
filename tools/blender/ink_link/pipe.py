"""Finds open Ink windows of the current user and asks them one thing at a time."""

import json
import os
import sys

LONGEST_ANSWER = 64 * 1024


class InkError(Exception):
    """A reason that can be shown as it is."""


def windows(group):
    """The address of every open Ink window in a group."""
    if sys.platform == "win32":
        root = "\\\\.\\pipe\\"
        prefix = f"ink.{_user()}.{group}-blender."
        return sorted(root + name for name in os.listdir(root) if name.startswith(prefix))
    if sys.platform == "darwin":
        folder = os.path.join(os.confstr("CS_DARWIN_USER_CACHE_DIR"), "ink")
        if not os.path.isdir(folder) or os.stat(folder).st_uid != os.geteuid():
            return []
        prefix = f"{group}-blender."
        return sorted(
            os.path.join(folder, name)
            for name in os.listdir(folder)
            if name.startswith(prefix) and not name.endswith(".lock")
        )
    raise InkError("Ink runs on Windows and macOS")


def ask(address, message):
    """Sends one message and waits for its answer. Call it away from Blender's main thread."""
    line = json.dumps(message).encode() + b"\n"
    try:
        answer = _ask_pipe(address, line) if sys.platform == "win32" else _ask_socket(address, line)
    except OSError as error:
        raise InkError("Ink can’t be reached. Check that it’s open.") from error
    try:
        answer = json.loads(answer)
    except ValueError as error:
        raise InkError("Ink closed the connection") from error
    if "error" in answer:
        raise InkError(answer["error"])
    return answer["result"]


def _ask_pipe(address, line):
    with open(address, "r+b", buffering=0) as pipe:
        # Another account can create a pipe with a matching name.
        if _owner(pipe) != _user():
            raise InkError("That Ink window belongs to another user")
        pipe.write(line)
        return pipe.readline(LONGEST_ANSWER)


def _ask_socket(address, line):
    import socket

    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.settimeout(150)
        stream.connect(address)
        stream.sendall(line)
        with stream.makefile("rb") as answer:
            return answer.readline(LONGEST_ANSWER)


if sys.platform == "win32":
    import ctypes
    import msvcrt
    from ctypes import wintypes

    _advapi = ctypes.WinDLL("advapi32", use_last_error=True)
    _kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    _kernel.GetCurrentProcess.restype = wintypes.HANDLE
    _kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    _kernel.LocalFree.argtypes = [ctypes.c_void_p]
    _kernel.LocalFree.restype = ctypes.c_void_p
    _advapi.OpenProcessToken.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.HANDLE),
    ]
    _advapi.GetTokenInformation.argtypes = [
        wintypes.HANDLE,
        ctypes.c_int,
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
    ]
    _advapi.ConvertSidToStringSidW.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
    _advapi.GetSecurityInfo.argtypes = [
        wintypes.HANDLE,
        ctypes.c_int,
        wintypes.DWORD,
        ctypes.POINTER(ctypes.c_void_p),
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_void_p),
    ]
    _advapi.GetSecurityInfo.restype = wintypes.DWORD

    def _sid_text(sid):
        text = ctypes.c_void_p()
        if not _advapi.ConvertSidToStringSidW(sid, ctypes.byref(text)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            return ctypes.wstring_at(text.value)
        finally:
            _kernel.LocalFree(text)

    def _user():
        token = wintypes.HANDLE()
        query, token_user = 0x0008, 1
        if not _advapi.OpenProcessToken(_kernel.GetCurrentProcess(), query, ctypes.byref(token)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            size = wintypes.DWORD()
            _advapi.GetTokenInformation(token, token_user, None, 0, ctypes.byref(size))
            data = ctypes.create_string_buffer(size.value)
            if not _advapi.GetTokenInformation(token, token_user, data, size, ctypes.byref(size)):
                raise ctypes.WinError(ctypes.get_last_error())
            return _sid_text(ctypes.cast(data, ctypes.POINTER(ctypes.c_void_p))[0])
        finally:
            _kernel.CloseHandle(token)

    def _owner(pipe):
        owner, descriptor = ctypes.c_void_p(), ctypes.c_void_p()
        kernel_object, owner_information = 6, 1
        status = _advapi.GetSecurityInfo(
            msvcrt.get_osfhandle(pipe.fileno()),
            kernel_object,
            owner_information,
            ctypes.byref(owner),
            None,
            None,
            None,
            ctypes.byref(descriptor),
        )
        if status:
            raise ctypes.WinError(status)
        try:
            return _sid_text(owner)
        finally:
            _kernel.LocalFree(descriptor)
