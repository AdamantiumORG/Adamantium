# Adamantium examples

Each directory is a complete Adamantium project. From the repository root, run:

```text
cargo run -p adamantium-cli -- run examples/hello_world
```

| Example | Demonstrates |
| --- | --- |
| [asynchronous](asynchronous/code/main.ad) | Cooperative tasks, isolated actors, channels, cancellation-ready scheduling |
| [hello_world](hello_world/code/main.ad) | Minimal native program |
| [console_input](console_input/code/main.ad) | Console line input and standard I/O |
| [fibonacci](fibonacci/code/main.ad) | Functions, recursion, and loops |
| [calculator](calculator/code/main.ad) | Enums, match, and arithmetic |
| [classes](classes/code/main.ad) | Construction, fields, and methods |
| [generics](generics/code/main.ad) | Generic function specialization |
| [enums](enums/code/main.ad) | Exhaustive enum matching |
| [traits](traits/code/main.ad) | Trait implementation by a class |
| [lists](lists/code/main.ad) | List mutation and iteration |
| [standard_modules](standard_modules/code/main.ad) | Mathematics, generic List algorithms, and descriptive statistics |
| [hash_collections](hash_collections/code/main.ad) | Generic HashMap and HashSet operations |

Examples only use behavior supported by the checked-in compiler. File access
is demonstrated separately by the AdamantiumFiles package, and an HTTP example
will be added when a supported networking package exists.
