#!/usr/bin/env python3
"""Ставит плагин Yacoder в Claude Code и Codex: MCP-сервер колонки, хуки и скилл.

Этот файл отдаёт сама колонка, уже со своим адресом и токеном. Повторный запуск обновляет установку.
Всё лежит в ~/.yacoder; удалить вместе с плагинами: `sh ~/.yacoder/remove.sh`.
"""
import json
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

BASE = __BASE__
TOKEN = __TOKEN__
VERSION = __VERSION__
SKILL = __SKILL__

ROOT = Path.home() / ".yacoder"
# Значок в списке плагинов Codex: приглашение терминала и звук.
ICON = (
    '<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">'
    '<rect width="256" height="256" rx="56" fill="#FF9044"/>'
    '<g fill="none" stroke="#fff" stroke-width="18" stroke-linecap="round" stroke-linejoin="round">'
    '<path d="M54 86l42 42-42 42M108 176h38"/><path d="M162 100a40 40 0 0 1 0 56M188 76a76 76 0 0 1 0 104"/>'
    '</g></svg>\n'
)
ABOUT = "Голосовая связь с кодером через Джарвиса"
# Дольше самого долгого вопроса: сам вопрос, ожидание ответа и очередь на занятой колонке.
TOOL_TIMEOUT_S = 420


def write(path, data):
    """Файлы с токеном читает только владелец."""
    path.parent.mkdir(parents=True, exist_ok=True)
    text = data if isinstance(data, str) else json.dumps(data, ensure_ascii=False, indent=2) + "\n"
    path.touch(mode=0o600, exist_ok=True)
    os.chmod(path, 0o600)
    path.write_text(text, encoding="utf-8")


def hook(client, seconds=10):
    """Событие уходит колонке, её ответ кодеру. Колонки нет в сети — хук молча ничего не делает."""
    command = (
        f'curl -sf --max-time {seconds} -K "$HOME/.yacoder/curl.cfg" -H "Content-Type: application/json" '
        f'--data-binary @- "{BASE}/api/coder/hook?client={client}" || true'
    )
    return {"type": "command", "command": command, "timeout": seconds + 5}


def hooks(client):
    one = [{"hooks": [hook(client)]}]
    events = {
        "UserPromptSubmit": one,
        "PostToolUse": [{"matcher": "mcp__.*yacoder.*__(voice_mode|say|ask)", "hooks": [hook(client)]}],
        "Stop": one,
        "SessionEnd": [{"hooks": [hook(client, 1)]}],
    }
    if client == "claude":
        events["Notification"] = [
            {"matcher": "permission_prompt|elicitation_dialog|agent_needs_input", "hooks": [hook(client)]}
        ]
        events["StopFailure"] = one
    else:
        events["PermissionRequest"] = one
    return {"hooks": events}


def build():
    write(ROOT / "curl.cfg", f'header = "Authorization: Bearer {TOKEN}"\n')
    url = f"{BASE}/api/coder/mcp"
    auth = {"Authorization": f"Bearer {TOKEN}"}

    market = ROOT / "claude"
    plugin = market / "plugin"
    write(market / ".claude-plugin" / "marketplace.json", {
        "name": "yacoder",
        "owner": {"name": "YaJarvis"},
        "plugins": [{"name": "yacoder", "source": "./plugin", "description": ABOUT}],
    })
    write(plugin / ".claude-plugin" / "plugin.json", {"name": "yacoder", "version": VERSION, "description": ABOUT})
    write(plugin / ".mcp.json", {"mcpServers": {"yacoder": {
        "type": "http", "url": url, "headers": auth, "timeout": TOOL_TIMEOUT_S * 1000,
    }}})
    write(plugin / "hooks" / "hooks.json", hooks("claude"))
    write(plugin / "skills" / "yacoder" / "SKILL.md", SKILL)

    market = ROOT / "codex"
    plugin = market / "plugin"
    write(market / ".agents" / "plugins" / "marketplace.json", {
        "name": "yacoder",
        "plugins": [{
            "name": "yacoder",
            "source": {"source": "local", "path": "./plugin"},
            "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
            "category": "Developer Tools",
        }],
    })
    write(plugin / ".codex-plugin" / "plugin.json", {
        "name": "yacoder", "version": VERSION, "description": ABOUT,
        "mcpServers": "./.mcp.json", "skills": "./skills/",
        "interface": {
            "displayName": "Yacoder", "shortDescription": ABOUT, "developerName": "YaJarvis",
            "category": "Developer Tools", "brandColor": "#FF9044",
            "composerIcon": "./assets/icon.svg", "logo": "./assets/icon.svg",
        },
    })
    write(plugin / "assets" / "icon.svg", ICON)
    write(plugin / ".mcp.json", {"mcpServers": {"yacoder": {
        "type": "http", "url": url, "http_headers": auth, "tool_timeout_sec": TOOL_TIMEOUT_S,
    }}})
    write(plugin / "hooks" / "hooks.json", hooks("codex"))
    write(plugin / "skills" / "yacoder" / "SKILL.md", SKILL)


def find(name, *places):
    found = shutil.which(name)
    if found:
        return found
    return next((str(p) for p in map(Path, places) if os.access(p, os.X_OK)), None)


def run(*args):
    done = subprocess.run(args, capture_output=True, text=True, timeout=120)
    return done.returncode == 0, (done.stderr or done.stdout).strip()


def write_remover(claude, codex):
    """Скрипт удаления с теми же путями к кодерам, какие нашлись при установке."""
    lines = ["#!/bin/sh", "# Убирает Yacoder с этого компьютера."]
    for tool, remove in ((claude, "uninstall"), (codex, "remove")):
        if tool:
            lines.append(f"{shlex.quote(tool)} plugin {remove} yacoder@yacoder")
            lines.append(f"{shlex.quote(tool)} plugin marketplace remove yacoder")
    lines.append('rm -rf "$HOME/.yacoder"')
    write(ROOT / "remove.sh", "\n".join(lines) + "\n")


def install(title, tool, remove, add):
    for args in remove:  # прошлой установки может не быть
        run(tool, *args)
    for args in add:
        ok, message = run(tool, *args)
        if not ok:
            print(f"{title}: не получилось ({message})")
            return False
    print(f"{title}: плагин Yacoder установлен.")
    return True


def main():
    home = Path.home()
    build()
    claude = find("claude", home / ".local/bin/claude", home / ".claude/local/claude")
    codex = find(
        "codex",
        "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
        "/Applications/Codex.app/Contents/Resources/codex",
        home / ".local/bin/codex",
    )
    write_remover(claude, codex)
    done = []
    if claude:
        done.append(install(
            "Claude Code", claude,
            [("plugin", "uninstall", "yacoder@yacoder"), ("plugin", "marketplace", "remove", "yacoder")],
            [("plugin", "marketplace", "add", str(ROOT / "claude")), ("plugin", "install", "yacoder@yacoder")],
        ))
    else:
        print("Claude Code не найден.")
    if codex:
        if install(
            "Codex", codex,
            [("plugin", "remove", "yacoder@yacoder"), ("plugin", "marketplace", "remove", "yacoder")],
            [("plugin", "marketplace", "add", str(ROOT / "codex")), ("plugin", "add", "yacoder@yacoder")],
        ):
            done.append(True)
            print("Codex: один раз подтвердите хуки: /hooks в терминале или Settings, Hooks в приложении.")
        else:
            done.append(False)
    else:
        print("Codex не найден.")
    if not done or not all(done):
        sys.exit(1)
    print("Готово. Откройте новую сессию и напишите: «общаемся через Джарвиса».")


if __name__ == "__main__":
    main()
