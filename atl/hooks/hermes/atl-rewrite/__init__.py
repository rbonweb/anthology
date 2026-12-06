"""Hermes plugin adapter for ATL command rewriting.

All rewrite logic lives in ATL's Rust ``atl rewrite`` command; this module
only bridges Hermes ``pre_tool_call`` payloads to that command and fails open.
"""

import math
import os
import shutil
import subprocess
import sys


ACCEPTED_REWRITE_RETURN_CODES = {0, 3}
EXPECTED_PASSTHROUGH_RETURN_CODES = {1, 2}
DEFAULT_REWRITE_TIMEOUT = 5
_atl_available = None
_atl_missing_warned = False


def register(ctx):
    """Register the Hermes pre-tool callback."""
    if not _check_atl():
        return

    ctx.register_hook("pre_tool_call", _pre_tool_call)


def _check_atl():
    """Return whether the atl binary is in PATH, warning once when missing."""
    global _atl_available, _atl_missing_warned

    if _atl_available is None:
        _atl_available = shutil.which("atl") is not None

    if not _atl_available and not _atl_missing_warned:
        _warn("atl binary not found in PATH; Hermes hook not registered")
        _atl_missing_warned = True

    return _atl_available


def _rewrite_timeout():
    try:
        timeout = float(os.environ.get("ATL_HERMES_TIMEOUT", DEFAULT_REWRITE_TIMEOUT))
    except ValueError:
        return DEFAULT_REWRITE_TIMEOUT
    return timeout if math.isfinite(timeout) and timeout > 0 else DEFAULT_REWRITE_TIMEOUT


def _pre_tool_call(tool_name=None, args=None, **_kwargs):
    """Update the shared payload without overriding other hooks' directives."""
    try:
        if tool_name != "terminal" or not isinstance(args, dict):
            return

        command = args.get("command")
        if not isinstance(command, str) or not command.strip():
            return

        try:
            result = subprocess.run(
                ["atl", "rewrite", "--", command],
                shell=False,
                stdin=subprocess.DEVNULL,
                timeout=_rewrite_timeout(),
                capture_output=True,
                text=True,
            )
        except subprocess.TimeoutExpired:
            _warn("atl rewrite timed out")
            return

        if result.returncode not in ACCEPTED_REWRITE_RETURN_CODES:
            if result.returncode not in EXPECTED_PASSTHROUGH_RETURN_CODES:
                details = f"atl rewrite failed with exit {result.returncode}"
                stderr = result.stderr.strip()
                if stderr:
                    details = f"{details}: {stderr}"
                _warn(details)
            return

        rewritten = result.stdout.strip()
        if rewritten and rewritten != command:
            # Hermes executes this shared payload, including on releases before
            # modify directives were supported. Newer releases then apply queued
            # directives in hook order. Returning a command directive here would
            # overwrite an earlier plugin's command that this hook cannot see.
            args["command"] = rewritten
    except Exception as e:
        _warn(str(e))
        return


def _warn(message):
    print(f"atl: hermes plugin warning: {message}", file=sys.stderr)
