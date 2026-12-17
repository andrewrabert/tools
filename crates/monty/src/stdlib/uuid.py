"""Python's uuid, as far as it is about random UUIDs."""

import _uuid


class UUID:
    def __init__(self, hex):
        self.hex = hex.replace("-", "")

    def __str__(self):
        digits = self.hex
        return f"{digits[:8]}-{digits[8:12]}-{digits[12:16]}-{digits[16:20]}-{digits[20:]}"

    def __repr__(self):
        return f"UUID('{self}')"

    def __eq__(self, other):
        return isinstance(other, UUID) and self.hex == other.hex


def uuid4():
    return UUID(_uuid.uuid4())
