"""One-shot: vendor minpeter/agent-android 0.1.0 crates (MIT, crates.io) into crates/agent-galaxy-*.

Renames crate names, Rust module paths, binary names and AGENT_ANDROID_* env vars. Leaves the helper DEX
Java class names (dev.agentandroid.*) untouched — they are compiled into the bundled .dex.
Usage: python3 scripts/vendor_upstream.py <dir with extracted agent-android-*-0.1.0 crates>
"""
from __future__ import annotations

import re
import shutil
import sys
from pathlib import Path

SRC = Path(sys.argv[1])
ROOT = Path(__file__).resolve().parent.parent
CRATES = {  # upstream dir -> our crate name
    "agent-android-protocol-0.1.0": "agent-galaxy-protocol",
    "agent-android-vision-0.1.0": "agent-galaxy-vision",
    "agent-android-core-0.1.0": "agent-galaxy-core",
    "agent-android-mcp-0.1.0": "agent-galaxy-mcp",
    "agent-android-0.1.0": "agent-galaxy",
}
INTERNAL = ["protocol", "vision", "core", "mcp"]


def rename_text(s: str) -> str:
    s = s.replace("agent_android", "agent_galaxy")
    s = s.replace("AGENT_ANDROID_", "AGENT_GALAXY_")
    s = re.sub(r"agent-android(?![-_]?helper\.dex)", "agent-galaxy", s)
    return s


def fix_manifest(text: str, crate_dir: str) -> str:
    text = rename_text(text)
    for name in INTERNAL:
        dep = f"agent-galaxy-{name}"
        text = re.sub(
            rf'\[dependencies\.{dep}\]\nversion = "[^"]+"',
            f'[dependencies.{dep}]\npath = "../{dep}"\nversion = "0.3.0"',
            text,
        )
    text = re.sub(r'^version = "0\.1\.0"', 'version = "0.3.0"', text, count=1, flags=re.M)
    text = re.sub(r'^repository = .*$', 'repository = "https://github.com/axwith/agent-galaxy"', text, flags=re.M)
    text = re.sub(r'^homepage = .*$', 'homepage = "https://github.com/axwith/agent-galaxy"', text, flags=re.M)
    return text


def main() -> None:
    out = ROOT / "crates"
    out.mkdir(exist_ok=True)
    for up, ours in CRATES.items():
        src, dst = SRC / up, out / (ours if ours != "agent-galaxy" else "agent-galaxy-cli")
        if dst.exists():
            shutil.rmtree(dst)
        shutil.copytree(src, dst, ignore=shutil.ignore_patterns("Cargo.lock", "Cargo.toml.orig", ".cargo_vcs_info.json"))
        for p in dst.rglob("*"):
            if p.is_file() and p.suffix in (".rs", ".toml", ".md", ".json"):
                p.write_text(rename_text(p.read_text()) if p.name != "Cargo.toml" else fix_manifest(p.read_text(), dst.name))
        for p in sorted(dst.rglob("*agent-android*"), reverse=True):
            if p.suffix != ".dex":
                p.rename(p.with_name(p.name.replace("agent-android", "agent-galaxy")))
        (dst / "Cargo.toml").write_text((dst / "Cargo.toml").read_text().replace("src/bin/agent-android-mcp.rs", "src/bin/agent-galaxy-mcp.rs"))
    shutil.copy(SRC / "agent-android-0.1.0" / "Cargo.lock", ROOT / "Cargo.lock")
    (ROOT / "Cargo.toml").write_text(
        '[workspace]\nresolver = "2"\nmembers = [\n'
        + "".join(f'    "crates/{d}",\n' for d in ["agent-galaxy-protocol", "agent-galaxy-vision", "agent-galaxy-core", "agent-galaxy-mcp", "agent-galaxy-cli"])
        + "]\n"
    )
    print("vendored into", out)


if __name__ == "__main__":
    main()
