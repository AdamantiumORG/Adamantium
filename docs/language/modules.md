# Modules

Load project files relative to `code` with `pack`:

```adamantium
pack utils/tools;
use utils/tools:calculate;
```

Call an unimported public symbol with `utils/tools:calculate()`. Use a list to import several symbols: `use utils:[first,second];`.

Installed WASM packages use `mod PackageName;` followed by the same `use` syntax. Project functions, classes, and enums are private by default.

Local WASM files declared in `requirement.toml` use their configured module
alias with `pack`, for example `pack LocalPackage;`. They use the same
`use LocalPackage:function;` imports and qualified calls as installed
packages. A local WASM file requires a companion `.toml` manifest describing
its function ABI.

The compiler bundles console I/O as `std/io`; no installation is needed:

```adamantium
pack std/io;
use std/io:[read,writeln];

fun main() {
    var name = read("Your name: ");
    writeln("Hello, " + name);
}
```

See [console I/O](../standard-library.md#console-input-and-output) for its API.

`std/collections` is also bundled. Use
`pack std/collections; use std/collections:[HashMap,HashSet];` to load hash maps
and sets; see the [collection API](../standard-library.md#hash-collections).
