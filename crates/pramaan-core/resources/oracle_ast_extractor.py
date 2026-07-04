"""Pramaan oracle-integrity Python full-AST extractor.

Stdlib-only (uses only the ``ast`` and ``json`` modules from the Python
standard library -- no pip dependency is introduced). Reads Python source
from stdin, parses it with ``ast.parse``, and writes a JSON description of
every ``test_*`` function to stdout: assertions (bare ``assert`` and
unittest-style ``self.assert*``/``self.fail*`` calls), skip/xfail/parametrize
decorators, ``pytest.raises``/``self.assertRaises`` blocks, and -- unlike the
line-window subset parser in ``crates/pramaan-core/src/lib.rs`` -- assertions
that live inside a helper function the test calls, and assertions nested
inside loops/branches/context managers within the test body itself.

Contract (consumed by ``discover_python_tests_via_ast`` in
``crates/pramaan-core/src/lib.rs``): a top-level JSON object

    {
      "parser_version": "cpython-<sys.version_info major.minor.micro>",
      "tests": [
        {
          "name": "test_x",
          "lineno": 10,
          "end_lineno": 14,
          "decorators": ["pytest.mark.skip", ...],
          "skipped": true/false,
          "skip_reason": "..." | null,
          "skip_markers": ["pytest.mark.skip", ...],
          "parametrized_case_count": 1,
          "assertions": [
            {"kind": "assert_stmt" | "assert_equal" | "assert_true" | ...,
             "text": "<unparsed source of the assertion>",
             "from_helper": false}
          ],
          "raises_blocks": ["ValueError", ...],
          "calls_helpers_with_assertions": ["helper_name", ...]
        }
      ],
      "errors": []
    }

On any parse failure the script writes ``{"error": "<message>"}`` to stdout
and exits with a non-zero status; the Rust caller treats that as a fail-closed
signal to fall back to the subset extractor, never a silent pass.
"""

import ast
import json
import sys


SKIP_DECORATOR_NAMES = {
    "skip",
    "skipif",
    "xfail",
}

UNITTEST_ASSERT_PREFIXES = ("assert", "fail")


def decorator_name(node):
    if isinstance(node, ast.Call):
        return decorator_name(node.func)
    if isinstance(node, ast.Attribute):
        base = decorator_name(node.value)
        return f"{base}.{node.attr}" if base else node.attr
    if isinstance(node, ast.Name):
        return node.id
    return None


def is_test_function(node):
    return isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name.startswith(
        "test_"
    )


def unparse(node):
    try:
        return ast.unparse(node)
    except Exception:
        return "<unparseable>"


def parametrized_case_count(decorators):
    count = 1
    for decorator in decorators:
        if not isinstance(decorator, ast.Call):
            continue
        name = decorator_name(decorator.func)
        if name != "pytest.mark.parametrize":
            continue
        if len(decorator.args) >= 2 and isinstance(
            decorator.args[1], (ast.List, ast.Tuple)
        ):
            count = max(count, len(decorator.args[1].elts))
    return count


def classify_unittest_call(attr_name):
    lower = attr_name.lower()
    if lower in ("asserttrue", "assertfalse"):
        return "assert_true"
    if lower in ("assertequal", "assertnotequal"):
        return "assert_equal"
    if lower in ("assertraises", "assertraisesregex"):
        return "assert_raises"
    if lower.startswith(UNITTEST_ASSERT_PREFIXES):
        return f"assert_{lower[6:]}" if lower.startswith("assert") else lower
    return None


class AssertionCollector(ast.NodeVisitor):
    """Walks a function body (including nested loops/branches/with-blocks)."""

    def __init__(self):
        self.assertions = []
        self.raises_blocks = []
        self.helper_calls = []

    def visit_Assert(self, node):  # noqa: N802 (ast visitor naming contract)
        self.assertions.append({"kind": "assert_stmt", "text": unparse(node), "from_helper": False})
        self.generic_visit(node)

    def visit_With(self, node):  # noqa: N802
        for item in node.items:
            call = item.context_expr
            if isinstance(call, ast.Call):
                name = decorator_name(call.func)
                if name in ("pytest.raises", "raises"):
                    if call.args:
                        self.raises_blocks.append(unparse(call.args[0]))
                    else:
                        self.raises_blocks.append("unknown_exception")
        self.generic_visit(node)

    def visit_Call(self, node):  # noqa: N802
        if isinstance(node.func, ast.Attribute):
            kind = classify_unittest_call(node.func.attr)
            if kind:
                receiver = node.func.value
                if isinstance(receiver, ast.Name) and receiver.id == "self":
                    self.assertions.append(
                        {"kind": kind, "text": unparse(node), "from_helper": False}
                    )
                    if kind == "assert_raises":
                        for arg in node.args[:1]:
                            self.raises_blocks.append(unparse(arg))
        elif isinstance(node.func, ast.Name):
            self.helper_calls.append(node.func.id)
        self.generic_visit(node)


def collect_top_level_functions(tree):
    return {
        node.name: node
        for node in ast.walk(tree)
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
    }


def iter_test_candidates(tree):
    """Yield test functions at module level and unittest-style test methods."""
    for node in ast.iter_child_nodes(tree):
        if is_test_function(node):
            yield node
        elif isinstance(node, ast.ClassDef):
            for member in node.body:
                if is_test_function(member):
                    yield member


def extract(source):
    tree = ast.parse(source)
    all_functions = collect_top_level_functions(tree)
    tests = []

    for node in iter_test_candidates(tree):
        if not is_test_function(node):
            continue

        decorators = list(node.decorator_list)
        decorator_names = [decorator_name(decorator) or "unknown" for decorator in decorators]

        skip_markers = []
        skipped = False
        skip_reason = None
        for decorator, name in zip(decorators, decorator_names):
            leaf = name.rsplit(".", 1)[-1]
            if leaf in SKIP_DECORATOR_NAMES:
                skipped = True
                marker = f"pytest.mark.{leaf}"
                skip_markers.append(marker)
                if isinstance(decorator, ast.Call):
                    for keyword in decorator.keywords:
                        if keyword.arg == "reason" and isinstance(
                            keyword.value, ast.Constant
                        ):
                            skip_reason = str(keyword.value.value)

        collector = AssertionCollector()
        for statement in node.body:
            collector.visit(statement)

        calls_helpers_with_assertions = []
        for helper_name in sorted(set(collector.helper_calls)):
            helper_node = all_functions.get(helper_name)
            if helper_node is None or helper_node is node:
                continue
            helper_collector = AssertionCollector()
            for statement in helper_node.body:
                helper_collector.visit(statement)
            if helper_collector.assertions:
                calls_helpers_with_assertions.append(helper_name)
                for assertion in helper_collector.assertions:
                    collector.assertions.append(
                        {
                            "kind": assertion["kind"],
                            "text": assertion["text"],
                            "from_helper": True,
                        }
                    )
                collector.raises_blocks.extend(helper_collector.raises_blocks)

        tests.append(
            {
                "name": node.name,
                "lineno": node.lineno,
                "end_lineno": getattr(node, "end_lineno", node.lineno),
                "decorators": decorator_names,
                "skipped": skipped,
                "skip_reason": skip_reason,
                "skip_markers": skip_markers,
                "parametrized_case_count": parametrized_case_count(decorators),
                "assertions": collector.assertions,
                "raises_blocks": sorted(set(collector.raises_blocks)),
                "calls_helpers_with_assertions": calls_helpers_with_assertions,
            }
        )

    return {
        "parser_version": f"cpython-{sys.version.split()[0]}",
        "tests": tests,
        "errors": [],
    }


def main():
    source = sys.stdin.read()
    try:
        result = extract(source)
    except SyntaxError as error:
        json.dump({"error": f"syntax_error: {error}"}, sys.stdout)
        sys.stdout.write("\n")
        return 1
    except Exception as error:  # noqa: BLE001 - fail closed with a visible reason
        json.dump({"error": f"unexpected_error: {error}"}, sys.stdout)
        sys.stdout.write("\n")
        return 1

    json.dump(result, sys.stdout)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
