#!/usr/bin/env python3
"""List static UI labels in the source that assets/i18n/ar.tsv does not translate yet.

    python3 tools/i18n_extract.py            # print missing labels
    python3 tools/i18n_extract.py --tsv      # print them as ready-to-fill TSV lines
"""
import os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STR = r'"((?:[^"\\]|\\.)*)"'
PATTERNS = [p.replace("STR", STR) for p in [
    r'\.label\(\s*STR', r'\.button\(\s*STR', r'RichText::new\(\s*STR', r'on_hover_text\(\s*STR',
    r'selectable_label\([^,]+,\s*STR', r'menu_button\(\s*STR', r'CollapsingHeader::new\(\s*STR',
    r'checkbox\([^,]+,\s*STR', r'radio_value\([^,]+,[^,]+,\s*STR', r'Button::new\(\s*STR',
    r'hint_text\(\s*STR', r'Window::new\(\s*STR', r'\.heading\(\s*STR', r'small_button\(\s*STR',
    r'Label::new\(\s*STR', r'\.strong\(\s*STR', r'ComboBox::from_label\(\s*STR',
    r'\.rb\(\s*ui,\s*"[^"]*",\s*STR', r'rail_action\(\s*ui,\s*"[^"]*",\s*STR', r'\.menu_item\(\s*STR',
]]

def known():
    keys = set()
    with open(os.path.join(ROOT, "assets/i18n/ar.tsv"), encoding="utf8") as f:
        for line in f:
            if line.strip() and not line.startswith("#") and "\t" in line:
                keys.add(line.split("\t", 1)[0].strip())
    return keys

def translated(text, keys):
    t = text.strip()
    cands = [t]
    for suf in ("...", "…", ":"):
        if t.endswith(suf):
            cands.append(t[: -len(suf)].rstrip())
    m = re.search(r"[A-Za-z0-9]", t)
    if m and m.start() > 0:
        r = t[m.start():]
        cands.append(r)
        for suf in ("...", "…", ":"):
            if r.endswith(suf):
                cands.append(r[: -len(suf)].rstrip())
    return any(c in keys for c in cands)

def main():
    keys, missing = known(), set()
    for top in ("src", "crates"):
        for dp, _, files in os.walk(os.path.join(ROOT, top)):
            for fn in files:
                if not fn.endswith(".rs"):
                    continue
                text = open(os.path.join(dp, fn), encoding="utf8", errors="ignore").read()
                for pat in PATTERNS:
                    for s in re.findall(pat, text):
                        if "{" in s or not re.search(r"[A-Za-z]{3}", s) or translated(s, keys):
                            continue
                        missing.add(s)
    for s in sorted(missing):
        print(f"{s}\t" if "--tsv" in sys.argv else s)
    print(f"# {len(missing)} untranslated labels", file=sys.stderr)

main()
