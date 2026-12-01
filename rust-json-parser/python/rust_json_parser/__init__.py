"""Parse, format, and benchmark JSON using the Rust extension.

``parse_json`` reads JSON text, ``parse_json_file`` reads a UTF-8 file, and
``dumps`` formats Python values. Parsed numbers are floats.

``benchmark_performance`` compares repeated parsing with Python's ``json`` and
``simplejson`` modules. Each parser performs 100 untimed warmup parses, followed
by ``iterations`` timed parses (1,000 by default). It returns total seconds in
the order Rust, json, simplejson and requires ``simplejson`` to be installed.
Zero iterations skips only the timed parses; warmup still runs. See each
function's docstring for accepted inputs, return values, examples, and exceptions.
"""

from ._rust_json_parser import parse_json, parse_json_file, dumps, benchmark_performance
