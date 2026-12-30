"""The command line each call starts, built from a closed list of options."""

from __future__ import annotations

import inspect
from typing import Any, Dict, List, Mapping

from .errors import ArgumentError

#: Options that become a flag of the command line.
FLAG_OPTIONS = {
    "model": "--model",
    "effort": "--effort",
    "output_schema": "--output-schema",
    "answer_shapes": "--answer-shape",
    "max_rounds": "--max-rounds",
    "max_tokens": "--max-tokens",
    "tools": "--tools",
    "no_shell": "--no-shell",
    "system_prompt": "--system-prompt",
    "incognito": "--incognito",
    "resume": "--resume",
}

#: Options that start or watch the process and become no flag.
PROCESS_OPTIONS = ("command", "cwd", "env", "abort", "on_stderr", "on_event")

#: Options only a session takes. ``trust_input_lines`` is a flag, and the other two are callbacks.
SESSION_ONLY_OPTIONS = ("trust_input_lines", "on_question", "on_error")

RUN_OPTION_NAMES = frozenset(FLAG_OPTIONS) | frozenset(PROCESS_OPTIONS)
SESSION_OPTION_NAMES = RUN_OPTION_NAMES | frozenset(SESSION_ONLY_OPTIONS)

_CALLBACKS = ("on_stderr", "on_event", "on_question", "on_error")


def _text(name: str, value: Any) -> str:
    if not isinstance(value, str) or value.strip() == "" or "\0" in value:
        raise ArgumentError(f"{name} must be a non-empty string")
    # The command line reads a word that starts with `-` as a flag, so it is refused here, before
    # any process is started, rather than being turned into a different command.
    if value.startswith("-"):
        raise ArgumentError(f'{name} must not start with "-"')
    return value


def _count(name: str, value: Any) -> str:
    if type(value) is not int or value < 1:
        raise ArgumentError(f"{name} must be a positive integer")
    return str(value)


def _switch(options: Mapping[str, Any], name: str) -> bool:
    value = options.get(name)
    if value is not None and type(value) is not bool:
        raise ArgumentError(f"{name} must be True or False")
    return value is True


def _check(options: Mapping[str, Any], allowed: "frozenset[str]") -> None:
    for name in options:
        if name not in allowed:
            raise ArgumentError(f"{name} is not an option of this library")
    for name in _CALLBACKS:
        callback = options.get(name)
        if callback is None:
            continue
        # The callbacks are called and never awaited, so an `async def` would do nothing.
        if (
            not callable(callback)
            or inspect.iscoroutinefunction(callback)
            or inspect.iscoroutinefunction(type(callback).__call__)
        ):
            raise ArgumentError(f"{name} must be a function that is not async")


def _flags(options: Mapping[str, Any]) -> List[str]:
    given: Dict[str, Any] = {name: value for name, value in options.items() if value is not None}
    for name in ("cwd", "command"):
        if name in given:
            _text(name, given[name])
    flags: List[str] = []
    for name in ("model", "effort", "output_schema"):
        if name in given:
            flags += [FLAG_OPTIONS[name], _text(name, given[name])]
    if "answer_shapes" in given:
        shapes = given["answer_shapes"]
        if not isinstance(shapes, Mapping) or not shapes:
            raise ArgumentError("answer_shapes must map at least one definition name to the path of a shape file")
        # One flag per definition, in the order given. A name holding `=` would move the split the
        # command line makes, so it is refused rather than passed on.
        for name, path in shapes.items():
            definition = _text("a definition name in answer_shapes", name)
            if "=" in definition:
                raise ArgumentError('a definition name in answer_shapes must not hold "="')
            flags += ["--answer-shape", f"{definition}={_text(f'answer_shapes.{definition}', path)}"]
    for name in ("max_rounds", "max_tokens"):
        if name in given:
            flags += [FLAG_OPTIONS[name], _count(name, given[name])]
    if "tools" in given:
        tools = given["tools"]
        if not isinstance(tools, (list, tuple)) or not tools:
            raise ArgumentError("tools must list at least one name")
        names = [_text("a tool name", tool) for tool in tools]
        if any("," in name for name in names):
            raise ArgumentError("a tool name must not hold a comma")
        flags += ["--tools", ",".join(names)]
    if _switch(options, "no_shell"):
        flags.append("--no-shell")
    if "system_prompt" in given:
        flags += ["--system-prompt", _text("system_prompt", given["system_prompt"])]
    if _switch(options, "incognito"):
        flags.append("--incognito")
    if "resume" in given:
        flags += ["--resume", _text("resume", given["resume"])]
    return flags


def run_arguments(prompt: str, options: Mapping[str, Any]) -> List[str]:
    """The command line of a one-shot run: one ``--json-stream`` run of one prompt (CLI-24)."""
    _check(options, RUN_OPTION_NAMES)
    return ["--json-stream", *_flags(options), "-p", _text("the prompt", prompt)]


def session_arguments(options: Mapping[str, Any]) -> List[str]:
    """The command line of a session: one process reading turns from stdin (CLI-36)."""
    _check(options, SESSION_OPTION_NAMES)
    flags = ["--json-stream", "--input-format", "lines"]
    if _switch(options, "trust_input_lines"):
        flags.append("--trust-input-lines")
    return flags + _flags(options)
