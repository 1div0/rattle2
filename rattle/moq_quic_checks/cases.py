"""Prints inputs, each as hexadecimal, for the functions of `cases.rt`, `flow.rt` and `rules.rt`: random scripts, and clients that say what a session may hear, in any
pieces and with any end, and much that it may not. The interpreter runs each function on all of them."""

import random

random.seed(29)

DIRECT, NEGOTIATED, UNNAMED = 0, 7, 10


def varint(value):
    """In moq-lite-07's form, where the leading ones count the bytes that follow."""
    return bytes([value]) if value < 0x80 else (value | 0x8000).to_bytes(2)


def message(*fields):
    body = b"".join(it if isinstance(it, bytes) else varint(it) for it in fields)
    return varint(len(body)) + body


def typed(kind, *fields):
    return varint(kind) + message(*fields)


def offer(*versions, tail=b"\0", count=None):
    """The SETUP that picks a version, in QUIC's varints."""
    body = bytes([len(versions) if count is None else count]) + b"".join((it | 3 << 62).to_bytes(8) for it in versions) + tail
    return b"\x20" + len(body).to_bytes(2) + body


SAID = varint(1) + bytes([1, 1, 0])
SUBSCRIBE = typed(2, 0, bytes([1]) + b"a", 0, 0, 0, bytes([1]) + b"v", bytes([1, 131, 0, 0, 0, 0]))
TRACK = typed(6, bytes([1]) + b"a", 0, 0, 0, bytes([1]) + b"v")
ANNOUNCED = varint(3) + typed(5, 0, 0, 1, b"\0\0")
ANY = [SAID, SUBSCRIBE, TRACK, ANNOUNCED, bytes([9]), bytes([255] * 9), bytes([0x3F]), varint(300) + b"\1\1\1", typed(2, 0), b"\x02\xff\xff", b""]

LITE = [0xFF0DAD07, 0xFF0DAD06, 0xFF0DAD01, 0xFF000012]
OFFERS = [
    offer(LITE[0]), offer(LITE[0]), offer(*LITE), offer(*reversed(LITE)), offer(*LITE[1:]), offer(), offer(LITE[0], tail=b""), offer(LITE[0], count=9),
    b"\x21" + offer(LITE[0])[1:], offer(LITE[0])[:7], b"\x20\xff\xff" + b"\0" * 40, offer(LITE[0]) + b"more",
]  # fmt: skip


class Client:
    def __init__(self, protocol, few=0, weather=0):
        self.script = bytearray([protocol, few, weather])
        self.streams = 0

    def open(self, is_bidi):
        self.script += bytes([1 if is_bidi else 0, 0])
        self.streams += 1
        return self.streams - 1

    def send(self, stream, data):
        """In pieces, also of a varint."""
        while data:
            count = random.choice([1, 2, 3, 8, 16, 64])
            size = min(count, len(data))
            # Up to 16 bytes of one each, or up to 64 of four.
            op = 2 + (size - 1) * 16 if size <= 16 else 3 + (size // 4 - 1) * 16
            size = size if size <= 16 else size // 4 * 4
            self.script += bytes([op, stream]) + data[:size]
            data = data[size:]
            if random.random() < 0.1:
                self.wait(random.randrange(60))

    def wait(self, millis):
        self.script += bytes([14, millis])

    def do(self, what, stream, code=0):
        self.script += bytes([what | code << 4, stream])


END, RESET, STOP = 8, 10, 11


def talking():
    client = Client(random.choice([DIRECT, DIRECT, NEGOTIATED, UNNAMED]), random.choice([0, 0, 1, 17, 200, random.randrange(256)]), random.randrange(8))
    if client.script[0] != DIRECT:
        stream = client.open(True)
        client.send(stream, random.choice(OFFERS))
        if random.random() < 0.4:
            random.choice([lambda: client.do(END, stream), lambda: client.do(RESET, stream, 3), lambda: client.do(STOP, stream, 3)])()
        if random.random() < 0.7:
            client.wait(80)
    for _ in range(random.randrange(1, 7)):
        if random.random() < 0.7:
            data = random.choice([(False, SAID), (True, SUBSCRIBE), (True, SUBSCRIBE), (True, TRACK), (False, ANNOUNCED)])
        else:
            data = random.random() < 0.5, random.choice(ANY)
        stream = client.open(data[0])
        client.send(stream, data[1])
        if random.random() < 0.5:
            client.do(random.choice([END, END, RESET, STOP]), stream if random.random() < 0.8 else random.randrange(16), random.randrange(16))
        if random.random() < 0.3:
            said = random.randbytes(random.randrange(20))
            client.script += bytes([12, len(said)]) + said
        if random.random() < 0.3:
            client.script += bytes([13, random.randrange(256)])
        if random.random() < 0.5:
            client.wait(random.randrange(256))
    return bytes(client.script)


def crowded():
    """More streams than the session has room for, of which some end."""
    client = Client(DIRECT, random.choice([0, 16, 32, 48]))
    client.send(client.open(False), SAID)
    for _ in range(random.randrange(5, 20)):
        stream = client.open(random.random() < 0.7)
        client.send(stream, random.choice([SUBSCRIBE, TRACK, b""]))
        if random.random() < 0.6:
            client.do(random.choice([END, RESET, STOP]), random.randrange(client.streams), random.randrange(16))
        if random.random() < 0.2:
            client.wait(random.randrange(100))
    return bytes(client.script)


def publishing():
    """Groups that arrive, over any network and with any windows."""
    script = bytearray([random.choice([DIRECT, DIRECT, NEGOTIATED, UNNAMED, random.randrange(16)]), random.randrange(8), random.randrange(256), random.randrange(256), random.randrange(256), random.randrange(256)])
    for _ in range(random.randrange(3, 14)):
        script += bytes([random.choice([0, 2, 2, 3, 6, 7, 8, 8, 9]), random.randrange(256)])
        if random.random() < 0.08:
            script += bytes([random.choice([12, 13, 14, 15]), random.randrange(48)])
    return bytes(script)


def flowing():
    """Groups one at a time, datagrams, resets, and subscriptions that are left."""
    script = bytearray([random.randrange(3), random.randrange(8), random.randrange(256), random.randrange(256), random.randrange(256)])
    for _ in range(random.randrange(1, 6)):
        script += bytes([random.randrange(8) + 8 * random.randrange(4), random.randrange(60)])
    return bytes(script)


def ruled():
    """One of the rules."""
    return bytes([random.randrange(2), random.randrange(256), random.randrange(10), random.randrange(9), random.randrange(2)]) + random.randbytes(8)


cases = [random.randbytes(6 + size) for size in range(0, 60, 2)]
for make in [talking, talking, crowded, publishing, publishing, flowing, ruled]:
    cases += [make() for _ in range(40)]
print(*dict.fromkeys(it.hex() for it in cases), sep="\n")
