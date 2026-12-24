"""Make the pair of keys that decides who may publish an update.

Run once, on a machine you trust, and never again unless the private half is lost or leaked.
The private half signs releases and lives only in the repository's secrets; the public half is
compiled into the program, and it is what makes an update from anybody else impossible to install.

    pip install cryptography
    python tools/make_update_key.py

It writes the public half into PUBLIC_KEY in src/update.rs and the private one into a file the
repository ignores. Put that file's contents into the repository secret UPDATE_SIGNING_KEY
(GitHub: Settings > Secrets and variables > Actions > New repository secret), then delete the file.

Losing the private key is not fatal: a new pair goes out with the next release and everyone
updates once by hand. Leaking it is: whoever has it can hand the program on someone else's machine
any executable they like.
"""
import re
from pathlib import Path

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ec

ROOT = Path(__file__).resolve().parents[1]
PRIVATE_FILE = ROOT / ".update-signing-key.pem"
SOURCE = ROOT / "src/update.rs"


def pair():
    """The private key as PEM, the public one as x and y in hex."""
    private = ec.generate_private_key(ec.SECP256R1())
    n = private.public_key().public_numbers()
    pem = private.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
    return pem, (n.x.to_bytes(32, "big") + n.y.to_bytes(32, "big")).hex()


if __name__ == "__main__":
    if PRIVATE_FILE.exists():
        raise SystemExit(f"{PRIVATE_FILE.name} is already here. Delete it on purpose if you really mean to replace the release key.")
    pem, public = pair()
    code, n = re.subn(r'(None => )"[^"]*"(,\n\};\n\n/// Always the newest)', rf'\1"{public}"\2', SOURCE.read_text(encoding="utf-8"))
    assert n == 1, "PUBLIC_KEY was not found in src/update.rs"
    PRIVATE_FILE.write_bytes(pem)
    SOURCE.write_text(code, encoding="utf-8", newline="\n")
    print(f"PUBLIC_KEY in src/update.rs is new. The private key is in {PRIVATE_FILE.name} (the repository ignores it):")
    print("put its whole contents into the repository secret UPDATE_SIGNING_KEY, then delete the file.")
