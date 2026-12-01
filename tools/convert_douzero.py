#!/usr/bin/env python3
"""Convert DouZero PyTorch checkpoints into the plain weight files the game embeds.

Uses only the standard library and never runs the checkpoint's pickle as code:
the unpickler accepts exactly the three names a DouZero state dict uses and
rejects anything else.

Usage: python3 -I tools/convert_douzero.py <dir with landlord*.ckpt> <output dir>

Output format (little endian): b"DZW1", u32 tensor count, then per tensor
u32 rank, u32 dims..., f32 values. Tensors follow the order in NAMES.
"""

import pickle
import struct
import sys
import zipfile
from collections import OrderedDict
from pathlib import Path

NAMES = [
    "lstm.weight_ih_l0", "lstm.weight_hh_l0", "lstm.bias_ih_l0", "lstm.bias_hh_l0",
    *(f"dense{i}.{part}" for i in range(1, 7) for part in ("weight", "bias")),
]
INPUTS = {"landlord": 373, "landlord_up": 484, "landlord_down": 484}


def shapes(position):
    width = INPUTS[position] + 128
    expected = {
        "lstm.weight_ih_l0": (512, 162), "lstm.weight_hh_l0": (512, 128),
        "lstm.bias_ih_l0": (512,), "lstm.bias_hh_l0": (512,),
        "dense1.weight": (512, width), "dense1.bias": (512,),
        "dense6.weight": (1, 512), "dense6.bias": (1,),
    }
    for i in range(2, 6):
        expected[f"dense{i}.weight"] = (512, 512)
        expected[f"dense{i}.bias"] = (512,)
    return expected


class FloatStorage:
    pass


def rebuild_tensor(storage, offset, size, stride, *_):
    return ("tensor", storage, offset, tuple(size), tuple(stride))


class SafeUnpickler(pickle.Unpickler):
    ALLOWED = {
        ("collections", "OrderedDict"): OrderedDict,
        ("torch._utils", "_rebuild_tensor_v2"): rebuild_tensor,
        ("torch", "FloatStorage"): FloatStorage,
    }

    def find_class(self, module, name):
        try:
            return self.ALLOWED[(module, name)]
        except KeyError:
            raise pickle.UnpicklingError(f"refusing {module}.{name}") from None

    def persistent_load(self, pid):
        kind, storage_type, key, _location, _count = pid
        if kind != "storage" or storage_type is not FloatStorage:
            raise pickle.UnpicklingError(f"unexpected storage {pid!r}")
        return key


def convert(checkpoint, position, output):
    with zipfile.ZipFile(checkpoint) as archive:
        prefix = archive.namelist()[0].split("/")[0]
        state = SafeUnpickler(archive.open(f"{prefix}/data.pkl")).load()
        expected = shapes(position)
        blob = bytearray(b"DZW1" + struct.pack("<I", len(NAMES)))
        for name in NAMES:
            kind, key, offset, size, stride = state[name]
            if size != expected[name]:
                raise ValueError(f"{position} {name}: shape {size}, expected {expected[name]}")
            contiguous = tuple(
                eval_stride(size, i) for i in range(len(size))
            )
            if stride != contiguous:
                raise ValueError(f"{position} {name}: non-contiguous stride {stride}")
            count = 1
            for dim in size:
                count *= dim
            raw = archive.read(f"{prefix}/data/{key}")[4 * offset : 4 * (offset + count)]
            if len(raw) != 4 * count:
                raise ValueError(f"{position} {name}: truncated data")
            values = struct.unpack(f"<{count}f", raw)
            if any(v != v or abs(v) > 1e6 for v in values):
                raise ValueError(f"{position} {name}: non-finite or extreme value")
            blob += struct.pack("<I", len(size)) + struct.pack(f"<{len(size)}I", *size) + raw
    output.write_bytes(bytes(blob))


def eval_stride(size, index):
    stride = 1
    for dim in size[index + 1 :]:
        stride *= dim
    return stride


def main():
    source, target = Path(sys.argv[1]), Path(sys.argv[2])
    target.mkdir(parents=True, exist_ok=True)
    for position in INPUTS:
        convert(source / f"{position}.ckpt", position, target / f"{position}.bin")
        print(f"{position}: ok")


if __name__ == "__main__":
    main()
