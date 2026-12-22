#!/usr/bin/env python3
"""index.json каталога из пакетов плагинов: plugin-index.py <папка с plugin-<id>-android-arm64.zip>."""
import json
import pathlib
import sys
import zipfile

KEYS = ("id", "name", "description", "version", "kind", "category", "icon", "provides", "author", "min_core")

folder = pathlib.Path(sys.argv[1])
items = []
for path in sorted(folder.glob("plugin-*-android-arm64.zip")):
    with zipfile.ZipFile(path) as package:
        manifest = json.loads(package.read("plugin.json"))
    item = {key: manifest[key] for key in KEYS if key in manifest}
    item["size"] = path.stat().st_size
    items.append(item)
if not items:
    sys.exit(f"нет пакетов плагинов в {folder}")
(folder / "index.json").write_text(json.dumps({"plugins": items}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
