"""Sign the installer and write latest.json, the description an installed copy reads.

Runs on the build server after the installer is built and before the release is created. The
private key arrives through the environment from the repository secret and is never written to disk.

    python tools/sign_release.py <OYShot.exe> <installer> <version> <download-url>

Writes latest.json next to the installer; it goes onto the release under exactly that name
(src/update.rs asks for it at releases/latest/download/latest.json).
"""
import json
import os
import subprocess
import sys
from pathlib import Path

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, utils


def main():
    if len(sys.argv) != 5:
        raise SystemExit(__doc__)
    program, installer, version, url = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4]

    pem = os.environ.get("UPDATE_SIGNING_KEY", "").strip()
    if not pem:
        raise SystemExit("UPDATE_SIGNING_KEY is not set: a release nobody can update to is worse than no release")
    if "-----BEGIN" not in pem:
        # pasted without its first and last line: what is left is the whole key, and the program's
        # own check below still decides whether it is the right one
        pem = f"-----BEGIN PRIVATE KEY-----\n{pem}\n-----END PRIVATE KEY-----"
    try:
        private = serialization.load_pem_private_key(pem.encode(), password=None)
    except (ValueError, TypeError) as e:
        # what is wrong with it, never what is in it
        raise SystemExit(f"UPDATE_SIGNING_KEY is not a readable PEM private key ({type(e).__name__}, {len(pem.splitlines())} lines)")

    # Windows wants the two halves end to end (r||s, 32 bytes each), not DER
    r, s = utils.decode_dss_signature(private.sign(installer.read_bytes(), ec.ECDSA(hashes.SHA256())))
    signature = (r.to_bytes(32, "big") + s.to_bytes(32, "big")).hex()

    # the program about to be published says whether it would take this: a private key that
    # drifted from PUBLIC_KEY would ship an update nobody can install
    if subprocess.run([str(program.resolve()), "--verify", str(installer), signature]).returncode:
        raise SystemExit("the key in UPDATE_SIGNING_KEY is not the pair of PUBLIC_KEY in src/update.rs")

    out = installer.parent / "latest.json"
    out.write_text(json.dumps({"version": version, "platforms": {"windows-x86_64": {"url": url, "signature": signature}}}, indent=2) + "\n", encoding="utf-8")
    print(f"signed {installer.name}, and the program's own check accepts it")


main()
