"""Python's tempfile."""

import pathlib

import _tempfile
import posix

mkdtemp = _tempfile.mkdtemp


def mkstemp(suffix=None, prefix=None, dir=None, text=False):
    return _tempfile.mkstemp(suffix, prefix, dir)


class _TemporaryFileWrapper:
    def __init__(self, fd, name, mode, delete, delete_on_close):
        self._fd = fd
        self.name = name
        self.closed = False
        self.mode = mode
        self._is_binary = "b" in mode
        self._delete = delete
        self._delete_on_close = delete_on_close

    def __enter__(self):
        return self

    def __exit__(self, exc, value, tb):
        self.close()
        if self._delete:
            pathlib.Path(self.name).unlink(missing_ok=True)

    def fileno(self):
        if self.closed:
            raise ValueError("I/O operation on closed file")
        return self._fd

    def readable(self):
        return "+" in self.mode

    def seek(self, offset, whence=0):
        return posix.lseek(self.fileno(), offset, whence)

    def tell(self):
        return posix.lseek(self.fileno(), 0, 1)

    def read(self, size=-1):
        rest, start = self._rest()
        if size is None or size < 0:
            size = len(rest)
        if self._is_binary:
            data = rest[:size]
            posix.lseek(self._fd, start + len(data), 0)
            return data
        # Every line ending is read as one "\n".
        taken = 0
        data = ""
        while len(data) < size and taken < len(rest):
            character = rest[taken]
            taken += 1
            if character == "\r":
                character = "\n"
                if rest[taken : taken + 1] == "\n":
                    taken += 1
            data += character
        posix.lseek(self._fd, start + len(rest[:taken].encode()), 0)
        return data

    def readline(self, size=-1):
        start = self.tell()
        data = self.read()
        newline = b"\n" if self._is_binary else "\n"
        end = data.find(newline) + 1 or len(data)
        if size is not None and size >= 0:
            end = min(end, size)
        self.seek(start)
        return self.read(end)

    def readlines(self):
        data = self.read()
        newline = b"\n" if self._is_binary else "\n"
        lines = [line + newline for line in data.split(newline)]
        last = lines.pop()[:-1]
        return [*lines, last] if last else lines

    def _rest(self):
        """What is left to read, and where it starts."""
        start = self.tell()
        if not self.readable():
            # io.UnsupportedOperation, which is an OSError.
            raise OSError("not readable")
        end = posix.lseek(self._fd, 0, 2)
        posix.lseek(self._fd, start, 0)
        rest = posix.read(self._fd, max(0, end - start))
        return rest if self._is_binary else rest.decode(), start

    def write(self, data):
        fd = self.fileno()
        if self._is_binary and not isinstance(data, bytes):
            raise TypeError(
                f"a bytes-like object is required, not '{type(data).__name__}'"
            )
        if not self._is_binary and not isinstance(data, str):
            raise TypeError(
                f"write() argument must be str, not {type(data).__name__}"
            )
        rest = data if self._is_binary else data.encode()
        while rest:
            rest = rest[posix.write(fd, rest) :]
        return len(data)

    def flush(self):
        # What is written is not held back.
        self.fileno()

    def close(self):
        if self.closed:
            return
        self.closed = True
        posix.close(self._fd)
        if self._delete and self._delete_on_close:
            pathlib.Path(self.name).unlink(missing_ok=True)


def NamedTemporaryFile(
    mode="w+b",
    *,
    suffix=None,
    prefix=None,
    dir=None,
    delete=True,
    delete_on_close=True,
):
    if mode not in ("w+b", "wb", "w+", "w"):
        raise ValueError(f"mode {mode!r} is not supported")
    fd, name = mkstemp(suffix=suffix, prefix=prefix, dir=dir)
    return _TemporaryFileWrapper(
        fd,
        name,
        mode=mode,
        delete=delete,
        delete_on_close=delete_on_close,
    )
