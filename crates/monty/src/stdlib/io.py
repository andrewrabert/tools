"""Python's io, as far as it is about text in memory."""


class StringIO:
    def __init__(self, initial_value=""):
        self.written = [initial_value]

    def write(self, s):
        self.written.append(s)
        return len(s)

    def getvalue(self):
        return "".join(self.written)
