"""Independently cross-check the verified AUR download and its files on Vulkan."""

import array
import hashlib
import io
from pathlib import Path
import struct
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parent
MAX_MESSAGE = 2 * 1024 * 1024 - 9


def messages(path, expected):
    with path.open('rb') as handle:
        archive = handle.read(MAX_MESSAGE + 1)
    if len(archive) > MAX_MESSAGE:
        raise SystemExit('Archive exceeds the optional GPU verifier size limit')
    if hashlib.sha256(archive).hexdigest() != expected:
        raise SystemExit('Archive differs from the pinned SHA-256')
    yield 'archive', archive
    total = 0
    with tarfile.open(fileobj=io.BytesIO(archive), mode='r:gz') as source:
        for member in source:
            if member.isdir():
                continue
            total += member.size
            if not member.isfile() or not 0 <= member.size <= MAX_MESSAGE or total > 48 * 1024 * 1024:
                raise SystemExit('Unsupported entry or size in GPU batch')
            with source.extractfile(member) as handle:
                yield member.name, handle.read()


def pack(inputs):
    # A count followed by ten words per record (two offsets and eight digest words).
    data = bytearray(struct.pack('<I', len(inputs)) + bytes(40 * len(inputs)))
    for index, (_, msg) in enumerate(inputs):
        padded = msg + b'\x80' + bytes((55 - len(msg)) % 64) + struct.pack('>Q', len(msg) * 8)
        words = array.array('I', padded)
        words.byteswap()  # SHA-256 uses big-endian words, the Linux x86_64 device uses little-endian.
        first = len(data) // 4
        data.extend(words.tobytes())
        struct.pack_into('<II', data, 4 + 40 * index, first, len(data) // 4)
    return data


def verify(inputs, result):
    if len(result) != 32 * len(inputs):
        raise SystemExit('Incomplete GPU result')
    for (name, msg), words in zip(inputs, struct.iter_unpack('<8I', result), strict=True):
        digest = struct.pack('>8I', *words)
        if digest != hashlib.sha256(msg).digest():
            raise SystemExit(f'GPU SHA-256 mismatch for {name!r}')


def main(path, expected):
    if sys.byteorder != 'little' or array.array('I').itemsize != 4:
        raise SystemExit('Requires little-endian 32-bit unsigned int')
    inputs = [('empty', b''), ('abc', b'abc')]
    inputs.extend((f'padding-{n}', bytes(range(n))) for n in (55, 56, 63, 64, 65, 119, 120))
    vectors = len(inputs)
    for pair in messages(path, expected):
        if len(inputs) >= 8192:
            raise SystemExit('Too many files for the optional GPU verifier')
        inputs.append(pair)
    files = len(inputs) - vectors - 1
    if not files:
        raise SystemExit('Empty source archive')
    with tempfile.TemporaryDirectory(prefix='asscode-vulkan-') as tmp:
        runner = Path(tmp) / 'batch'
        shader = Path(tmp) / 'sha256.spv'
        batch = Path(tmp) / 'messages.bin'
        batch.write_bytes(pack(inputs))
        subprocess.run(['glslc', '--target-env=vulkan1.0', ROOT / 'sha256.comp', '-o', shader], check=True)
        subprocess.run(['spirv-val', '--target-env', 'vulkan1.0', shader], check=True)
        subprocess.run(['g++', '-std=c++17', '-O1', '-Wall', '-Wextra', '-Werror', ROOT / 'batch.cpp',
                        '-lvulkan', '-o', runner], check=True)
        verify(inputs, subprocess.check_output([runner, shader, batch]))
    print(f'GPU matched SHA-256 for the archive, {files} files and {vectors} test vectors.')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        raise SystemExit('usage: check.py SOURCE.tar.gz EXPECTED_SHA256')
    main(Path(sys.argv[1]), sys.argv[2])
