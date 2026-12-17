"""asyncio.subprocess, by a name that Monty can import."""

import _asyncio_subprocess

PIPE = -1
DEVNULL = -3


class Process:
    def __init__(self, pid):
        self.pid = pid
        self.returncode = None

    async def communicate(self, input=None):
        """Give the program its stdin, and wait for its end and its output."""
        if input is not None and not isinstance(input, bytes):
            raise TypeError(
                f"a bytes-like object is required, not '{type(input).__name__}'"
            )
        completed = await _asyncio_subprocess.communicate(self.pid, input)
        self.returncode, stdout, stderr = completed
        return stdout, stderr


async def create_subprocess_exec(
    program,
    *args,
    stdin=None,
    stdout=None,
    stderr=None,
    cwd=None,
    env=None,
):
    pid = _asyncio_subprocess.spawn(
        [program, *args],
        stdin=stdin,
        stdout=stdout,
        stderr=stderr,
        cwd=cwd,
        env=env,
    )
    return Process(pid)
