#!/usr/bin/env python3
"""What the delivery consists of: CycloneDX 1.6 and the texts of the licenses.

    sbom.py <directory for the result> [list of the packages of the image]

Called by `./deploy.sh bundle` and CI. Reads Cargo.lock, pnpm-lock.yaml and the
sources of the dependencies that the build has already downloaded; opens no
connections. The optional list is made by `dpkg-query -W -f
'${Package}\\t${Version}\\t${Architecture}\\n'` in the image.
"""

import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import tomllib
import uuid
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Rust licenses are checked by cargo-deny; these are for npm.
ALLOWED_NPM = {"MIT", "ISC", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "OFL-1.1"}
TEXTS = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense)", re.I)


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout


def texts_in(directory):
    """Top-level files and `LICENSES/`: that is where crates keep them."""
    found = []
    for p in sorted(directory.iterdir()):
        if TEXTS.match(p.name):
            files = sorted(p.iterdir()) if p.is_dir() else [p]
            found += [f for f in files if f.is_file()]
    return found


def closure(nodes, start, build):
    """Packages that `start` needs; with `build`, also those that only
    compile it."""
    seen, todo = set(), [start]
    while todo:
        n = todo.pop()
        if n in seen:
            continue
        seen.add(n)
        for d in nodes[n]["deps"]:
            kinds = {k["kind"] for k in d["dep_kinds"]}
            if None in kinds or (build and "build" in kinds):
                todo.append(d["pkg"])
    return seen


def bundled_c(name, version, directory):
    """C libraries compiled from the sources inside `-sys` crates: scanners
    look for them under their own names."""
    if name == "libsqlite3-sys":
        header = (directory / "sqlite3/sqlite3.h").read_text(errors="replace")
        v = re.search(r'#define SQLITE_VERSION\s+"([^"]+)"', header).group(1)
        return {"name": "sqlite", "version": v, "license": "blessing",
                "cpe": f"cpe:2.3:a:sqlite:sqlite:{v}:*:*:*:*:*:*:*"}
    if name == "zstd-sys":
        v = version.split("+zstd.")[1]
        return {"name": "zstd", "version": v, "license": "BSD-3-Clause",
                "cpe": f"cpe:2.3:a:facebook:zstandard:{v}:*:*:*:*:*:*:*"}
    return None


def rust():
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    sums = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    found = {}
    for root, target in [("jmaps", None), ("mapengine-wasm", "wasm32-unknown-unknown")]:
        if target is None:
            host = run("rustc", "-vV").decode()
            target = re.search(r"^host: (.+)$", host, re.M).group(1)
        meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked",
                              "--filter-platform", target))
        packages = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        start = next(i for i, p in packages.items() if p["name"] == root)
        shipped = closure(nodes, start, False)
        for i in closure(nodes, start, True):
            p = packages[i]
            if p["source"] is None:
                continue  # Our own code: the main component.
            name, version = p["name"], p["version"]
            purl = f"pkg:cargo/{name}@{version}"
            c = {
                "type": "library", "bom-ref": purl, "name": name, "version": version,
                "purl": purl, "scope": "required" if i in shipped else "excluded",
                "licenses": [{"expression": re.sub(r"\s*/\s*|\s+OR\s+", " OR ", p["license"])}],
            }
            if sums.get((name, version)):
                c["hashes"] = [{"alg": "SHA-256", "content": sums[name, version]}]
            old = found.get(purl)
            if old is None or c["scope"] == "required":
                found[purl] = (c, Path(p["manifest_path"]).parent)
            extra = bundled_c(name, version, Path(p["manifest_path"]).parent)
            if extra and i in shipped:
                license = extra.pop("license")
                ref = f"pkg:generic/{extra['name']}@{extra['version'].replace('+', '%2B')}"
                found[ref] = ({"type": "library", "bom-ref": ref, "purl": ref, **extra,
                               "scope": "required",
                               "licenses": [{"expression": license}]}, None)
    return found


def npm():
    lock = (ROOT / "pnpm-lock.yaml").read_text()
    sums = dict(re.findall(r"^  '?((?:@[^@\s']+)?[^@\s']+@[^\s:']+)'?:\n"
                           r"    resolution: \{integrity: sha512-([^,}\s]+)", lock, re.M))
    listed = json.loads(run("pnpm", "--filter", "@jafari/maps-web...", "licenses", "list",
                            "--prod", "--json"))
    found = {}
    for license, packages in listed.items():
        if license not in ALLOWED_NPM:
            sys.exit(f"npm: license {license!r} of {packages[0]['name']} is not allowed")
        for p in packages:
            for version, path in zip(p["versions"], p["paths"], strict=True):
                name = p["name"]
                purl = f"pkg:npm/{name.replace('@', '%40')}@{version}"
                c = {
                    "type": "library", "bom-ref": purl, "name": name, "version": version,
                    "purl": purl, "scope": "required",
                    "licenses": [{"expression": license}],
                }
                integrity = sums.get(f"{name}@{version}")
                if integrity is None:
                    sys.exit(f"npm: {name}@{version} is not in pnpm-lock.yaml")
                c["hashes"] = [{"alg": "SHA-512",
                                "content": base64.b64decode(integrity).hex()}]
                found[purl] = (c, Path(path))
    return found


def debian(listing):
    found = {}
    for line in listing.read_text().splitlines():
        name, version, arch = line.split("\t")
        purl = f"pkg:deb/debian/{name}@{version.replace('+', '%2B')}?arch={arch}&distro=debian-13"
        found[purl] = ({"type": "library", "bom-ref": purl, "name": name,
                        "version": version, "purl": purl, "scope": "required"}, None)
    return found


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    parts = rust() | npm()
    if len(sys.argv) > 2:
        parts |= debian(Path(sys.argv[2]))
    font = "pkg:generic/inter-font"
    parts[font] = ({"type": "file", "bom-ref": font, "name": "Inter (subset)",
                    "scope": "required", "licenses": [{"expression": "OFL-1.1"}]},
                   ROOT / "crates/mapengine/assets")

    components = [parts[k][0] for k in sorted(parts)]
    # The same content gives the same file.
    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if not epoch:
        epoch = run("git", "log", "-1", "--format=%ct").decode()
    digest = hashlib.sha256(json.dumps(components, sort_keys=True).encode()).hexdigest()
    main_ref = f"pkg:generic/jafari-maps@{version}"
    bom = {
        "$schema": "http://cyclonedx.org/schema/bom-1.6.schema.json",
        "bomFormat": "CycloneDX", "specVersion": "1.6", "version": 1,
        "serialNumber": f"urn:uuid:{uuid.uuid5(uuid.NAMESPACE_URL, digest)}",
        "metadata": {
            "timestamp": datetime.fromtimestamp(int(epoch), timezone.utc)
            .strftime("%Y-%m-%dT%H:%M:%SZ"),
            "component": {"type": "application", "bom-ref": main_ref, "name": "jafari-maps",
                          "version": version, "purl": main_ref,
                          "licenses": [{"expression": "Apache-2.0"}]},
        },
        "components": components,
        "dependencies": [{"ref": main_ref, "dependsOn": sorted(parts)}],
    }
    (out / "sbom.cdx.json").write_text(json.dumps(bom, indent=1, ensure_ascii=False) + "\n")

    # Texts: every different one once, with everybody it belongs to.
    texts, without = {}, []
    for key in sorted(parts):
        c, directory = parts[key]
        if directory is None or c["scope"] == "excluded":
            continue
        label = f"{c['name']} {c.get('version', '')}".strip()
        files = texts_in(directory) if directory.name != "assets" \
            else sorted(directory.glob("*OFL*"))
        for f in files:
            texts.setdefault(f.read_text(errors="replace").strip(), []).append(label)
        if not files:
            without.append(f"{label}: {c['licenses'][0]['expression']}")
    with (out / "THIRD-PARTY-LICENSES.txt").open("w") as f:
        f.write("Third-party software in Jafari Maps and its licenses.\n")
        for text, owners in sorted(texts.items(), key=lambda t: t[1]):
            f.write(f"\n{'=' * 79}\n{', '.join(sorted(set(owners)))}\n{'-' * 79}\n{text}\n")
        if without:
            f.write(f"\n{'=' * 79}\nPublished without a license file; the license is named in "
                    "the package itself:\n" + "".join(f"  {w}\n" for w in without))
    shipped = sum(c["scope"] == "required" for c in components)
    print(f"SBOM: {len(components)} components, {shipped} are shipped; "
          f"{len(texts)} license texts, {len(without)} packages have none")


if __name__ == "__main__":
    main()
