"""Build and inspect the PWQ catalogue subset of OCI Image Layout v1.

No daemon, tar extraction, network, executable configuration or platform selection.
Only canonical JSON leaves this boundary. Always check the resulting package with
the native catalogue reader before accepting it.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import tempfile
import zlib

from build import catalogue

INDEX = "application/vnd.oci.image.index.v1+json"
MANIFEST = "application/vnd.oci.image.manifest.v1+json"
TYPE = "application/vnd.pwq.library.v1"
EMPTY = "application/vnd.oci.empty.v1+json"
TAR = "application/vnd.oci.image.layer.v1.tar"
LAYOUT = {"imageLayoutVersion": "1.0.0"}
METADATA = {"name", "publisher", "description", "version", "id"}
LIMIT = 65536


def require(condition):
    if not condition:
        raise ValueError("Unsupported or invalid PWQ plugin artifact")


def encode(obj):
    return json.dumps(obj, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False, sort_keys=True).encode()


def decode(data):
    # Forbid duplicate keys, noncanonical escapes, trailing payloads and ambiguous encodings.
    obj = json.loads(data.decode("utf-8"))
    require(isinstance(obj, dict) and encode(obj) == data)
    return obj


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def layer(name, obj):
    raw = encode(obj)
    info = tarfile.TarInfo(name)
    info.size = len(raw)
    info.mode = 0o444
    return info.tobuf(tarfile.USTAR_FORMAT) + raw + bytes(-len(raw) % 512 + 1024)


def package(entry, dest):
    """Produce a deterministic two-layer artifact without adding repository files."""
    dest.mkdir()
    blobs = dest / "blobs" / "sha256"
    blobs.mkdir(parents=True)

    def write(kind, data):
        key = digest(data)
        (blobs / key[7:]).write_bytes(data)
        return {"mediaType": kind, "digest": key, "size": len(data)}

    metadata = {k: entry[k] for k in METADATA}
    ui = {k: v for k, v in entry.items() if k not in METADATA and k != "official"}
    layers = [write(TAR, layer("metadata.json", metadata)), write(TAR, layer("ui.json", ui))]
    manifest = write(MANIFEST, encode({
        "schemaVersion": 2, "mediaType": MANIFEST, "artifactType": TYPE,
        "config": write(EMPTY, b"{}"), "layers": layers,
    }))
    (dest / "oci-layout").write_bytes(encode(LAYOUT))
    (dest / "index.json").write_bytes(encode({
        "schemaVersion": 2, "mediaType": INDEX, "manifests": [manifest]}))
    return manifest["digest"]


def read_regular(directory, name):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    with os.fdopen(fd, "rb") as stream:
        meta = os.fstat(fd)
        require(stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1 and meta.st_size <= LIMIT)
        data = stream.read(LIMIT + 1)
        require(len(data) == meta.st_size)
        return data


def exact_entries(directory, names):
    # Bound work even for an untrusted layout with a large number of stray blobs.
    remaining = set(names)
    with os.scandir(directory) as entries:
        for item in entries:
            require(item.name in remaining)
            remaining.remove(item.name)
    require(not remaining)


def inspect(root, expected):
    """Verify a digest-pinned layout in place. Never follow a submitted path."""
    fds = []
    try:
        for path in (root, "blobs", "sha256"):
            fds.append(os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
                               dir_fd=fds[-1] if fds else None))
        directory, blob_root, blobs = fds
        exact_entries(directory, {"oci-layout", "index.json", "blobs"})
        exact_entries(blob_root, {"sha256"})
        require(read_regular(directory, "oci-layout") == encode(LAYOUT))
        index = decode(read_regular(directory, "index.json"))
        descriptors = index.pop("manifests")
        require(index == {"schemaVersion": 2, "mediaType": INDEX})
        require(isinstance(descriptors, list) and len(descriptors) == 1)
        require(descriptors[0]["digest"] == expected)
        seen = set()

        def blob(desc, media):
            require(set(desc) == {"mediaType", "digest", "size"} and desc["mediaType"] in media)
            key = desc["digest"]
            require(re.fullmatch(r"sha256:[a-f0-9]{64}", key) and key not in seen)
            seen.add(key)
            data = read_regular(blobs, key[7:])
            require(type(desc["size"]) is int and desc["size"] == len(data) and digest(data) == key)
            return data

        manifest = decode(blob(descriptors[0], {MANIFEST}))
        require(blob(manifest.pop("config"), {EMPTY}) == b"{}")
        layers = manifest.pop("layers")
        require(manifest == {"schemaVersion": 2, "mediaType": MANIFEST, "artifactType": TYPE})
        require(isinstance(layers, list) and len(layers) == 2)
        result = {}
        for desc, name in zip(layers, ("metadata.json", "ui.json"), strict=True):
            data = blob(desc, {TAR, TAR + "+gzip"})
            if desc["mediaType"].endswith("+gzip"):
                stream = zlib.decompressobj(31)
                data = stream.decompress(data, LIMIT + 1)
                require(len(data) <= LIMIT and stream.eof and not stream.unused_data)
            # Rebuild and compare the entire archive. Reject additional headers,
            # links, alternate paths, whiteouts, executable bits and nonzero padding.
            require(len(data) >= 1536)
            info = tarfile.TarInfo.frombuf(data[:512], "ascii", "strict")
            require(info.name == name and info.isreg() and 0 < info.size <= 32768)
            obj = decode(data[512:512 + info.size])
            require(layer(name, obj) == data)
            if name == "metadata.json":
                require(set(obj) == METADATA)
            else:
                require(set(obj) in ({"pages"}, {"pages", "components"}))
            result.update(obj)
        exact_entries(blobs, {key[7:] for key in seen})
        return result | {"official": False}
    finally:
        for fd in reversed(fds):
            os.close(fd)


def admit(root, expected, checker):
    entry = inspect(root, expected)
    with tempfile.TemporaryDirectory() as temp:
        candidate = Path(temp) / "index.json"
        candidate.write_bytes(catalogue([entry]))
        subprocess.run([str(checker.resolve()), str(candidate)], check=True, timeout=30)
    return entry


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(required=True, dest="action")
    pack = actions.add_parser("pack")
    pack.add_argument("source", type=Path)
    pack.add_argument("layout", type=Path)
    scan = actions.add_parser("scan")
    scan.add_argument("layout", type=Path)
    scan.add_argument("--digest", required=True)
    scan.add_argument("--checker", type=Path, default=Path("target/debug/check-library"))
    args = parser.parse_args()
    try:
        if args.action == "pack":
            require(args.source.stat().st_size <= LIMIT)
            print(package(json.loads(args.source.read_text(encoding="utf-8")), args.layout))
        else:
            entry = admit(args.layout, args.digest, args.checker)
            print(json.dumps(entry, indent=2, ensure_ascii=False))
    except (ValueError, KeyError, TypeError, RecursionError, OSError, tarfile.TarError,
            zlib.error, subprocess.SubprocessError):
        sys.exit("Plugin rejected. Check the artifact, digest and native catalogue validator.")


if __name__ == "__main__":
    main()
