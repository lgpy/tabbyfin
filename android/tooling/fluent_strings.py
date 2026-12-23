#!/usr/bin/env python3
"""Generate Android string resources from Tabbyfin's Fluent catalogs.

Host-only, offline, byte-reproducible. Reads
``crates/i18n/i18n/{en,es,pt-PT}/tabbyfin.ftl`` and emits:

- ``android/app/src/main/res/values/strings.xml``        (en, the default)
- ``android/app/src/main/res/values-es/strings.xml``
- ``android/app/src/main/res/values-pt-rPT/strings.xml``
- ``android/app/src/main/java/io/github/lgpy/tabbyfin/slice/StringArgs.kt``
  (Fluent message id -> format-argument names in positional order, so the
  shell can render ``BridgeException.Coded.messageId`` + ``args``)

docs/RUNE_PORT.md mandates generated Kotlin resources ("Keep Fluent as source
initially; core returns message IDs/args and Kotlin resources are generated").
The approach is ported from the host-only spike generator
(refs/vibe/reaped/fluent-kotlin-spike-prep-14f08132265a) but written in Python
so this slice adds ZERO Rust changes: a Rust generator bin would need a
workspace Cargo.toml edit and a Cargo.lock rewrite, both forbidden here.

Fluent subset covered (verified against the catalogs; anything else is a hard
error so catalog evolution cannot silently produce wrong output):

- simple text messages, single line
- named variable placeables ``{ $name }``
- select expressions ``{ $sel -> [key] text *[other] text }``:
  plural selects (all keys CLDR categories) -> ``<plurals>``;
  identifier selects -> SKIPPED with a warning (not representable in
  strings.xml; only ``player-info-reason`` today)
- ``#``/``##``/``###`` comments (skipped)

Not used in the catalogs and rejected if they appear: terms, attributes,
message/term references, NUMBER()/DATETIME(), literals in placeables, nested
selects, positional arguments, multiline text values.

Mappings:
- Fluent id ``login-wrong-credentials`` -> resource name ``login_wrong_credentials``
  (Android resource names cannot contain ``-``).
- ``{ $name }`` -> positional ``%N$s`` (N = first-appearance order).
- literal ``%`` -> ``%%`` in strings that have format args; strings without
  args that contain ``%`` get ``formatted="false"``.
- ``'`` -> ``\'`` (aapt2 requirement); ``&`` ``<`` ``>`` XML-escaped.

Cross-locale safety: an id whose KIND (string vs plurals) or ARG ORDER differs
between locales is skipped in ALL locales with a loud warning (Android
resources cannot express per-locale structure; today only
``player-info-channel-count`` conflicts). Arg-order consistency is what makes
the single generated StringArgs map (from en) valid for every locale.

Usage:
    python android/tooling/fluent_strings.py           # regenerate in place
    python android/tooling/fluent_strings.py --check   # byte-compare, exit 1 on drift
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
CATALOG_DIR = ROOT / "crates" / "i18n" / "i18n"
RES_DIR = ROOT / "android" / "app" / "src" / "main" / "res"
STRING_ARGS_KT = (
    ROOT / "android" / "app" / "src" / "main" / "java"
    / "io" / "github" / "lgpy" / "tabbyfin" / "slice" / "StringArgs.kt"
)
GENERATOR_REL = "android/tooling/fluent_strings.py"

LOCALES = [("en", "values"), ("es", "values-es"), ("pt-PT", "values-pt-rPT")]

CLDR_PLURAL_KEYS = {"zero", "one", "two", "few", "many", "other"}

ID_RE = re.compile(r"^[a-z][a-z0-9-]*$")
ARG_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
HEADER_RE = re.compile(r"^([A-Za-z][A-Za-z0-9_-]*)[ \t]*=[ \t]*(.*)$")
VARIANT_RE = re.compile(r"^[ \t]*(\*?)\[([^\]]+)\][ \t]*(.*)$")
PLACEABLE_RE = re.compile(r"\{([^{}]*)\}")
VAR_RE = re.compile(r"^\$([A-Za-z_][A-Za-z0-9_]*)$")


class FluentError(Exception):
    """Unsupported or malformed Fluent construct — fail loudly, never guess."""


# ---------------------------------------------------------------------------
# Parsing
# ---------------------------------------------------------------------------

class Message:
    def __init__(self, mid, kind, parts=None, args=(), selector=None, variants=None):
        self.id = mid
        self.kind = kind  # "string" | "plurals" | "identifier-select"
        self.parts = parts or []          # [("text", s) | ("var", n) | ("select", sel, variants)]
        self.args = list(args)            # string: format args, first-appearance order
        self.selector = selector          # plurals: selector variable name
        self.variants = variants or []    # plurals: [(key, is_default, parts)]
        self.format_args = []             # plurals: vars displayed anywhere, first-appearance


def parse_pattern(text, mid):
    """Split a single-line Fluent pattern into text/var parts. Only { $name }."""
    parts = []
    pos = 0
    for m in PLACEABLE_RE.finditer(text):
        if m.start() > pos:
            parts.append(("text", text[pos:m.start()]))
        content = m.group(1).strip()
        vm = VAR_RE.match(content)
        if not vm:
            raise FluentError(
                f"{mid}: unsupported placeable {{{content}}} "
                "(only {{ $name }} variable placeables are supported)"
            )
        parts.append(("var", vm.group(1)))
        pos = m.end()
    if pos < len(text):
        parts.append(("text", text[pos:]))
    return parts


def parse_select_inner(inner, mid):
    """Parse the inside of a select placeable: '$sel ->' + variant lines."""
    m = re.match(r"^\$([A-Za-z_][A-Za-z0-9_]*)\s*->(.*)$", inner.strip(), re.DOTALL)
    if not m:
        raise FluentError(f"{mid}: unsupported placeable content: {inner.strip()!r}")
    selector, rest = m.group(1), m.group(2)
    variants = []
    for line in rest.split("\n"):
        if not line.strip():
            continue
        vm = VARIANT_RE.match(line)
        if not vm:
            raise FluentError(f"{mid}: bad select variant line: {line!r}")
        is_default = vm.group(1) == "*"
        key = vm.group(2).strip()
        text = vm.group(3)
        if "->" in text:
            raise FluentError(f"{mid}: nested select expressions are not supported")
        variants.append((key, is_default, parse_pattern(text.strip(), mid)))
    if not variants:
        raise FluentError(f"{mid}: select expression with no variants")
    defaults = [v for v in variants if v[1]]
    if len(defaults) != 1:
        raise FluentError(f"{mid}: select needs exactly one *[default] variant")
    return selector, variants, defaults[0][0]


def parse_value(mid, value):
    """Tokenize a whole message value into text/var/select parts.

    Brace-matching scanner: a '{' starts a placeable that runs to its matching
    '}' (selects contain nested { $var } placeables, hence depth counting).
    """
    parts = []
    pos = 0
    text = value.strip()
    while pos < len(text):
        if text[pos] == "{":
            depth = 1
            j = pos + 1
            while j < len(text) and depth > 0:
                if text[j] == "{":
                    depth += 1
                elif text[j] == "}":
                    depth -= 1
                j += 1
            if depth != 0:
                raise FluentError(f"{mid}: unbalanced braces in value")
            inner = text[pos + 1:j - 1]
            stripped_inner = inner.strip()
            vm = VAR_RE.match(stripped_inner)
            if vm:
                parts.append(("var", vm.group(1)))
            elif "->" in stripped_inner:
                selector, variants, default_key = parse_select_inner(inner, mid)
                parts.append(("select", selector, variants, default_key))
            else:
                raise FluentError(
                    f"{mid}: unsupported placeable {{{stripped_inner}}} "
                    "(only {{ $name }} and select expressions are supported)"
                )
            pos = j
        else:
            nxt = text.find("{", pos)
            if nxt == -1:
                nxt = len(text)
            chunk = text[pos:nxt]
            if "\n" in chunk:
                raise FluentError(
                    f"{mid}: multiline text outside select variants is not supported: {chunk!r}"
                )
            parts.append(("text", chunk))
            pos = nxt
    return parts


def vars_of(parts):
    seen = []
    for part in parts:
        if part[0] == "var" and part[1] not in seen:
            seen.append(part[1])
        elif part[0] == "select":
            for _key, _default, vparts in part[2]:
                for v in vars_of(vparts):
                    if v not in seen:
                        seen.append(v)
    return seen


def parse_message(mid, value):
    parts = parse_value(mid, value)
    selects = [p for p in parts if p[0] == "select"]
    if len(selects) > 1:
        raise FluentError(f"{mid}: multiple select expressions are not supported")
    if not selects:
        return Message(mid, "string", parts=parts, args=vars_of(parts))

    _tag, selector, variants, default_key = selects[0]
    keys = [v[0] for v in variants]
    if not all(k in CLDR_PLURAL_KEYS for k in keys):
        return Message(mid, "identifier-select", parts=parts, selector=selector, variants=variants)
    if default_key != "other":
        raise FluentError(f"{mid}: plural default variant is {default_key!r}, expected 'other'")
    msg = Message(mid, "plurals", parts=parts, selector=selector, variants=variants)
    msg.format_args = vars_of(parts)
    return msg


def parse_catalog(path):
    messages = []
    lines = path.read_text(encoding="utf-8").split("\n")
    i = 0
    while i < len(lines):
        line = lines[i]
        if not line.strip() or line.startswith("#"):
            i += 1
            continue
        m = HEADER_RE.match(line)
        if not m:
            raise FluentError(f"{path.name}:{i + 1}: not a message header: {line!r}")
        mid, rest = m.group(1), m.group(2)
        if not ID_RE.match(mid):
            raise FluentError(f"{path.name}:{i + 1}: unexpected message id {mid!r}")
        value_lines = [rest]
        j = i + 1
        while j < len(lines) and lines[j][:1] in (" ", "\t"):
            value_lines.append(lines[j])
            j += 1
        messages.append(parse_message(mid, "\n".join(value_lines)))
        i = j
    ids = [m.id for m in messages]
    if len(ids) != len(set(ids)):
        raise FluentError(f"{path.name}: duplicate message ids")
    return messages


# ---------------------------------------------------------------------------
# Emission
# ---------------------------------------------------------------------------

def resource_name(mid):
    name = mid.replace("-", "_")
    if not re.match(r"^[a-z][a-z0-9_]*$", name):
        raise FluentError(f"{mid}: cannot map to an Android resource name")
    return name


def escape_text(text, has_args):
    out = (
        text.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("'", "\\'")
    )
    if has_args:
        out = out.replace("%", "%%")
    return out


def emit_parts(parts, args):
    """Render text/var parts with positional %N$s placeholders."""
    index = {name: i + 1 for i, name in enumerate(args)}
    out = []
    for part in parts:
        kind, value = part[0], part[1]
        if kind == "text":
            out.append(escape_text(value, has_args=bool(args)))
        elif kind == "var":
            out.append(f"%{index[value]}$s")
        else:
            raise AssertionError(f"unexpected part {part!r} at emission time")
    return "".join(out)


def emit_locale(messages, locale, skipped):
    # NB: no "--" anywhere inside the XML comment (invalid per the XML spec).
    lines = [
        '<?xml version="1.0" encoding="utf-8"?>',
        f"<!-- GENERATED by {GENERATOR_REL} from crates/i18n/i18n/{locale}/tabbyfin.ftl.",
        "     Do not edit by hand. Regenerate and verify with the commands",
        "     documented in android/README.md. -->",
        "<resources>",
    ]
    n_strings = n_plurals = 0
    for msg in messages:
        if msg.id in skipped:
            continue
        name = resource_name(msg.id)
        if msg.kind == "string":
            body = emit_parts(msg.parts, msg.args)
            formatted = ""
            if not msg.args and "%" in body:
                formatted = ' formatted="false"'
            lines.append(f'    <string name="{name}"{formatted}>{body}</string>')
            n_strings += 1
        elif msg.kind == "plurals":
            lines.append(f'    <plurals name="{name}">')
            for key, _default, vparts in msg.variants:
                # Substitute the select with this variant's parts across the
                # WHOLE pattern (a select can have trailing text after it).
                item_parts = []
                for part in msg.parts:
                    if part[0] == "select":
                        item_parts.extend(vparts)
                    else:
                        item_parts.append(part)
                body = emit_parts(item_parts, msg.format_args)
                if not msg.format_args and "%" in body:
                    raise FluentError(
                        f"{msg.id}: plural item with literal % and no format args"
                    )
                lines.append(f'        <item quantity="{key}">{body}</item>')
            lines.append("    </plurals>")
            n_plurals += 1
        else:
            raise AssertionError("identifier-select must be skipped before emission")
    lines.append("</resources>")
    return "\n".join(lines) + "\n", n_strings, n_plurals


def emit_string_args(en_messages, skipped):
    entries = []
    plurals = []
    for msg in en_messages:
        if msg.id in skipped:
            continue
        if msg.kind == "string" and msg.args:
            entries.append((msg.id, msg.args))
        elif msg.kind == "plurals":
            plurals.append((msg.id, msg.selector))
            if msg.format_args:
                entries.append((msg.id, msg.format_args))
    lines = [
        f"// GENERATED by {GENERATOR_REL} from crates/i18n/i18n/en/tabbyfin.ftl.",
        "// Do not edit. Regenerate: python android/tooling/fluent_strings.py",
        "package io.github.lgpy.tabbyfin.slice",
        "",
        "/**",
        " * Fluent message id -> format-argument names in positional order, matching",
        " * the %1$s... placeholders in the generated strings.xml. Used to render",
        " * BridgeException.Coded (messageId + args) into a localized string.",
        " * Plural selectors are listed in [pluralSelector]; the quantity argument",
        " * is passed to getQuantityString separately from these format args.",
        " */",
        "object StringArgs {",
    ]
    if entries:
        lines.append("    val byMessageId: Map<String, List<String>> = mapOf(")
        for mid, args in entries:
            arg_list = ", ".join(f'"{a}"' for a in args)
            lines.append(f'        "{mid}" to listOf({arg_list}),')
        lines.append("    )")
    else:
        lines.append("    val byMessageId: Map<String, List<String>> = emptyMap()")
    if plurals:
        lines.append("    val pluralSelector: Map<String, String> = mapOf(")
        for mid, selector in plurals:
            lines.append(f'        "{mid}" to "{selector}",')
        lines.append("    )")
    else:
        lines.append("    val pluralSelector: Map<String, String> = emptyMap()")
    lines.append("}")
    return "\n".join(lines) + "\n", len(entries), len(plurals)


# ---------------------------------------------------------------------------
# Driver
# ---------------------------------------------------------------------------

def build_outputs():
    catalogs = {}
    for locale, _dir in LOCALES:
        catalogs[locale] = parse_catalog(CATALOG_DIR / locale / "tabbyfin.ftl")

    by_id = {locale: {m.id: m for m in msgs} for locale, msgs in catalogs.items()}
    all_ids = set()
    for locale in by_id:
        all_ids |= set(by_id[locale])

    warnings = []
    skipped = {}  # id -> reason

    # ID-set differences across locales: warn only (Android falls back to en).
    for locale in by_id:
        missing = all_ids - set(by_id[locale])
        if missing:
            warnings.append(f"{locale}: missing ids present elsewhere: {sorted(missing)}")

    for mid in sorted(all_ids):
        kinds = {}
        orders = {}
        for locale in by_id:
            msg = by_id[locale].get(mid)
            if msg is None:
                continue
            kinds[locale] = msg.kind
            if msg.kind == "string":
                orders[locale] = ("string", tuple(msg.args))
            elif msg.kind == "plurals":
                orders[locale] = ("plurals", msg.selector, tuple(msg.format_args))
            else:
                orders[locale] = ("identifier-select",)
        if len(set(kinds.values())) > 1:
            skipped[mid] = f"kind conflict across locales: {kinds}"
            continue
        if len(set(orders.values())) > 1:
            skipped[mid] = f"argument-order conflict across locales: {orders}"
            continue
        kind = next(iter(kinds.values()))
        if kind == "identifier-select":
            skipped[mid] = "identifier select (not representable in strings.xml)"

    for mid, reason in skipped.items():
        warnings.append(f"SKIP {mid}: {reason}")

    outputs = {}  # relative path -> bytes
    summary = []
    for locale, res_dir in LOCALES:
        xml, n_strings, n_plurals = emit_locale(catalogs[locale], locale, skipped)
        rel = f"android/app/src/main/res/{res_dir}/strings.xml"
        outputs[rel] = xml.encode("utf-8")
        summary.append(f"{locale}: {n_strings} strings, {n_plurals} plurals -> {rel}")

    kt, n_entries, n_plural_selectors = emit_string_args(catalogs["en"], skipped)
    outputs[
        "android/app/src/main/java/io/github/lgpy/tabbyfin/slice/StringArgs.kt"
    ] = kt.encode("utf-8")
    summary.append(
        f"StringArgs.kt: {n_entries} messages with args, "
        f"{n_plural_selectors} plural selectors"
    )
    return outputs, summary, warnings


def main():
    check = "--check" in sys.argv[1:]
    outputs, summary, warnings = build_outputs()

    for line in summary:
        print(line)
    for w in warnings:
        print(f"warning: {w}", file=sys.stderr)

    if check:
        ok = True
        for rel, expected in outputs.items():
            path = ROOT / rel
            if not path.exists():
                print(f"MISMATCH {rel}: missing (run the generator)")
                ok = False
            elif path.read_bytes() != expected:
                print(f"MISMATCH {rel}: differs from generated output (regenerate)")
                ok = False
            else:
                print(f"OK {rel}")
        if not ok:
            print("strings are STALE — run: python android/tooling/fluent_strings.py")
            return 1
        print("all generated files are up to date")
        return 0

    for rel, data in outputs.items():
        path = ROOT / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        print(f"wrote {rel} ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
