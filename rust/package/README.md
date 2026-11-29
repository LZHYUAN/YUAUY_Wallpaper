# T084 · Windows x64 developer ZIP

The developer ZIP is an unpack-and-run copy of the explicit smoke executable. Production installation, signing, login launch, migration and uninstall remain blocked. [Release decision](../../specs/001-rust-wallpaper-app/evidence/release-gate.md).

## Stage and verify the audited build

Use a fresh output directory. This recipe runs from the repository root on Linux with Python 3 and `sha256sum`. It uses the locally cached Windows CI ZIP created by [run 46226630306](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46226630306), artifact `15296441269`, at `270c2e1`. The inspected Rust inputs are identical at `f695f1e`. Only one named executable is read from that ZIP. The payload also includes a public configuration example and developer launch notes.

```bash
python3 - /tmp/yuauy-owned-270c2e1.SUg2HU/artifact.zip <<'PY'
from hashlib import sha256
from pathlib import Path
import json
import sys
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

def digest(data):
    return sha256(data).hexdigest()

source = Path(sys.argv[1])
if digest(source.read_bytes()) != "48bcad4361768c42fdb2866d11e29a6d5012561a125196395e7a2dcfaf5913ad":
    raise SystemExit("CI artifact hash mismatch")
with ZipFile(source) as bundle:
    exe = bundle.read("target/x86_64-pc-windows-msvc/release/yuauy-wallpaper.exe")
if digest(exe) != "043595837cfc1a9d959f454991ef5011991a788fb68a9762c0b05f8b0c91615b":
    raise SystemExit("CI executable hash mismatch")
pe_offset = int.from_bytes(exe[60:64], "little")
if exe[:2] != b"MZ" or exe[pe_offset:pe_offset + 6] != b"PE\x00\x00\x64\x86":
    raise SystemExit("Expected a Windows x64 PE executable")

payload = {
    "yuauy-wallpaper.exe": exe,
    "config.example.yaml": Path(
        "specs/001-rust-wallpaper-app/contracts/config.example.yaml"
    ).read_bytes(),
    "DEVELOPER.txt": (
        "Developer diagnostics for Windows 11 x64. Production startup is gated.\r\n"
        "From PowerShell run .\\yuauy-wallpaper.exe --owned-smoke for hidden WARP.\r\n"
        "On an authorized interactive desktop use --owned-tray-smoke for the test tray.\r\n"
        "The YAML is a schema example. The smoke commands create temporary settings.\r\n"
        "Quit the smoke before removing the extracted developer directory.\r\n"
    ).encode("ascii"),
}
manifest = {
    "kind": "developer-smoke-only",
    "source_commit": "270c2e1",
    "ci_run": 46226630306,
    "ci_artifact": 15296441269,
    "target": "x86_64-pc-windows-msvc",
    "files": {
        name: {"bytes": len(data), "sha256": digest(data)}
        for name, data in payload.items()
    },
}
out = Path("rust/target/developer-package-f695f1e")
out.mkdir()
archive = out / "yuauy-developer-windows-x64.zip"
with ZipFile(archive, "w") as bundle:
    for name, data in sorted(payload.items()):
        bundle.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
    bundle.writestr(
        ZipInfo("manifest.json"),
        json.dumps(manifest, indent=2, sort_keys=True).encode() + b"\n",
        compress_type=ZIP_DEFLATED,
    )
with ZipFile(archive) as bundle:
    if sorted(bundle.namelist()) != sorted([*payload, "manifest.json"]):
        raise SystemExit("Unexpected ZIP members")
    if bundle.testzip() is not None:
        raise SystemExit("ZIP CRC check failed")
    if json.loads(bundle.read("manifest.json")) != manifest:
        raise SystemExit("Manifest mismatch")
    for name, expected in manifest["files"].items():
        data = bundle.read(name)
        if len(data) != expected["bytes"] or digest(data) != expected["sha256"]:
            raise SystemExit(f"Payload verification failed for {name}")
(out / "SHA256SUMS").write_text(
    f"{digest(archive.read_bytes())}  {archive.name}\n", encoding="ascii"
)
print(f"PASS {archive} ({archive.stat().st_size} bytes, {len(payload)} verified payloads)")
PY
(cd rust/target/developer-package-f695f1e && sha256sum -c SHA256SUMS)
```

## Removal and path changes

Quit the developer smoke, close the example YAML if it is open, and delete only the dedicated directory where you extracted these developer files. Preserve any user files added there. A moved developer executable can be started from its new location with the same explicit argument. Running or moving this package requires no Run entry.

For future production uninstall, retain the verified installation's canonical executable path and ownership record. With explicit uninstall intent, inspect only `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `YUAUY_Wallpaper`. Remove only a `REG_SZ` exactly matching the recorded fully quoted command for that installation, then verify absence. Absence is an idempotent success. Preserve other names, other registry types, commands with arguments, different paths and ambiguous registrations. Stop on read failures or changed identity. Scope any cooperating writers to the same per-user lock. The registry adapter's separate read and delete calls do not make an atomic compare-and-delete against noncooperating writers. Establish how to handle that race before shipping automatic cleanup. Offer an explicit owner-confirmed path repair for an enabled installation that moves. Normal Quit leaves the user's sign-in preference alone.

The existing mock tests cover immediate read-back, denial, moved-path repair by explicit enable and preservation of a differently named entry. The existing toggle can delete a stale same-name value and is unsuitable as a cleanup implementation. Exact-match transactional uninstall was designed here and remains unimplemented and untested. [Registry audit](../../specs/001-rust-wallpaper-app/evidence/security-review.md).

## Audit result

**PASS** for developer staging and archive integrity. The recipe printed 394,803 bytes and three verified payloads. `sha256sum -c SHA256SUMS` and `unzip -t` both passed. ZIP SHA-256 is `f0b4882e9c4e873438f4cc564ed13bef7465e790bbc8c6a498cd0dba8eaf5633`. A disposable local extraction rechecked every payload against the manifest, removed only the four staged files and verified that a sibling file and a user-added file inside the extraction survived. The Linux `--test autostart_registry` command passed all five existing mocks. No registry action was performed. Windows launch of the staged ZIP, production packaging and exact-match sign-in cleanup are **BLOCKED / NOT TESTED**.
