"""Pretty-print JSON or compare parsing times with Rust, json, and simplejson.

After installing the extension, pass JSON text or a file path::

    python -m rust_json_parser '{"name": "Alice"}'

The CLI reads existing files as UTF-8 and treats other inputs as JSON text.
Output uses two-space indentation. An explicit input takes precedence over
standard input. Without an input argument, the CLI reads piped input; in an
interactive terminal, it prints usage and exits with status 1.

To benchmark generated user records at three sizes::

    python -m rust_json_parser --benchmark

The small, medium, and large datasets contain 100, 1,000, and 10,000 users.
Each record includes nested objects, arrays, strings, numbers, booleans, and
null. For each dataset, every parser performs 100 untimed warmup parses followed
by 1,000 timed parses. Timings are total seconds and exclude data generation,
module imports, warmup, and printing. Rust timings include conversion to Python
objects. The output labels each dataset and reports whether Rust is faster,
slower, or equally fast compared with Python's json and simplejson.

Arguments are read directly from ``sys.argv``. Pretty-printing uses only the
first argument and ignores the rest. Benchmark mode uses generated data,
ignores additional arguments and standard input, and exits after all three
sizes. Use ``-h`` or ``--help`` to see the options. See the repository README
for release-build and pure-Python simplejson setup instructions.

Parsing and I/O errors go to standard error and cause exit status 1. Parse
failures and files that are not valid UTF-8 are reported as invalid JSON;
other read failures are reported as file errors.
"""

import json
import os.path
import sys

import rust_json_parser as rjp


USAGE = "usage: python -m rust_json_parser [-h | --help | --benchmark | INPUT]"

def create_sample_json(user_count=1000):
    """Generate deterministic JSON containing user_count nested user records."""
    users = [
        {
            "id": i,
            "name": f"User {i}",
            "email": f"user{i}@example.com",
            "active": i % 2 == 0,
            "roles": ["reader", "contributor"],
            "preferences": {"theme": "dark", "notifications": True},
            "last_login": None,
        }
        for i in range(user_count)
    ]
    return json.dumps({"users": users})

def read_input(input_data):
    """Read an existing UTF-8 file or return the supplied JSON text unchanged."""
    if os.path.isfile(input_data):
        with open(input_data, 'r', encoding='utf-8') as file:
            return file.read()
    return input_data


def display_benchmark_result(rust_time, python_json_time, simplejson_time):
    """Print total parsing times in seconds and each comparison with Rust."""
    print(f"Rust:             {rust_time:.6f}s")
    for name, duration in [
        ("Python json (C)", python_json_time),
        ("simplejson", simplejson_time),
    ]:
        if rust_time < duration:
            comparison = f"Rust is {duration / rust_time:.2f}x faster"
        elif rust_time > duration:
            comparison = f"Rust is {rust_time / duration:.2f}x slower"
        else:
            comparison = "Rust is equally fast"
        print(f"{name + ':':<17}{duration:.6f}s  ({comparison})")



try:
    if len(sys.argv) > 1 and sys.argv[1] in ("-h", "--help"):
        print(USAGE)
        print("\nPretty-print JSON or compare parser timings.")
        print("\nINPUT               JSON text or UTF-8 file path; omit to read piped input")
        print("-h, --help          Show this help and exit")
        print("--benchmark         Benchmark generated datasets of 100, 1,000, and 10,000 users")
        print("                    Each parser: 100 untimed warmup parses, then 1,000 timed parses")
        print("                    Timings are total seconds; extra arguments and stdin are ignored")
        sys.exit(0)

    if len(sys.argv) > 1 and sys.argv[1] == "--benchmark":
        sizes = {"small": 100, "medium": 1000, "large": 10000}
        for sample_type, user_count in sizes.items():
            print(f"Running benchmark for {sample_type} batch of {user_count} items...")
            sample = create_sample_json(user_count)
            timings = rjp.benchmark_performance(sample)
            display_benchmark_result(*timings)
            print()  # Add a blank line between benchmark runs
        sys.exit(0)

    if len(sys.argv) > 1:
        input_data = read_input(sys.argv[1])
    elif not sys.stdin.isatty():
        input_data = sys.stdin.read()
    else:
        print(USAGE, file=sys.stderr)
        sys.exit(1)

    parsed_json = rjp.parse_json(input_data)
    print(rjp.dumps(parsed_json, indent=2))
except IOError as e:
    print(f"Error: cannot read file - {e}", file=sys.stderr)
    sys.exit(1)
except ValueError as e:
    print(f"Error: Invalid JSON - {e}", file=sys.stderr)
    sys.exit(1)
except Exception as e:
    print(f"An unexpected error occurred: {e}", file=sys.stderr)
    sys.exit(1)
