#!/usr/bin/env python3
"""Signs files in minisign's format with a TEST key.

Only for the updater's test fixtures and the local test update
(`scripts/serve-test-update.sh`): real releases are signed by the
`minisign` tool in the release workflow, with the official key.

Uses only Python's standard library and `openssl` (3.0 or newer, for
Ed25519), so nothing has to be installed on a developer's machine.

Usage:

    scripts/test-minisign.py keygen <name>
        writes <name>.pem (the secret key, a test key only) and <name>.pub
    scripts/test-minisign.py sign <name> <file> <trusted comment>
        writes <file>.minisig

The signature is minisign's "pre-hashed" kind: Ed25519 over the file's
BLAKE2b-512 hash, then a global signature over that signature and the
trusted comment, so the comment can't be changed either.
"""

import base64
import hashlib
import subprocess
import sys
import tempfile
from pathlib import Path


def openssl(*arguments, data=None):
    return subprocess.run(
        ["openssl", *arguments], input=data, capture_output=True, check=True
    ).stdout


def ed25519_sign(secret_key_path, data):
    # Ed25519 signs in one pass, so openssl wants a file it can measure,
    # not a pipe.
    with tempfile.NamedTemporaryFile() as data_file:
        data_file.write(data)
        data_file.flush()
        return openssl(
            "pkeyutl", "-sign", "-inkey", str(secret_key_path), "-rawin", "-in", data_file.name
        )


def raw_public_key(secret_key_path):
    # The DER form of an Ed25519 public key ends with its 32 raw bytes.
    der = openssl("pkey", "-in", str(secret_key_path), "-pubout", "-outform", "DER")
    return der[-32:]


def key_id(public_key):
    # Any 8 bytes do, as long as the key and its signatures agree.
    return hashlib.blake2b(public_key, digest_size=8).digest()


def keygen(name):
    secret_path = Path(f"{name}.pem")
    secret_path.write_bytes(openssl("genpkey", "-algorithm", "ed25519"))
    public_key = raw_public_key(secret_path)
    line = base64.b64encode(b"Ed" + key_id(public_key) + public_key).decode()
    Path(f"{name}.pub").write_text(
        f"untrusted comment: minisign public key (TEST key)\n{line}\n"
    )


def sign(name, file_path, trusted_comment):
    secret_path = Path(f"{name}.pem")
    public_key = raw_public_key(secret_path)
    data = Path(file_path).read_bytes()
    file_hash = hashlib.blake2b(data, digest_size=64).digest()
    signature = ed25519_sign(secret_path, file_hash)
    global_signature = ed25519_sign(secret_path, signature + trusted_comment.encode())
    text = (
        "untrusted comment: signature from a TEST key\n"
        + base64.b64encode(b"ED" + key_id(public_key) + signature).decode()
        + "\n"
        + f"trusted comment: {trusted_comment}\n"
        + base64.b64encode(global_signature).decode()
        + "\n"
    )
    Path(f"{file_path}.minisig").write_text(text)


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "keygen":
        keygen(sys.argv[2])
    elif len(sys.argv) == 5 and sys.argv[1] == "sign":
        sign(sys.argv[2], sys.argv[3], sys.argv[4])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
